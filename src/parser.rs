use super::*;
use crate::ir::{Op, Test};
use quick::HashSet;
use std::{
    cell::{Cell, RefCell},
    sync::atomic::{AtomicUsize, Ordering},
};
mod table;
pub type Block = Vec<(usize, Stmt)>;
#[derive(Clone, Debug)]
pub struct Function(
    pub Vec<(Rc<str>, String)>,
    pub String,
    pub Block,
    pub Option<Rc<ModuleSource>>,
    /// What the last parameters are when a call says nothing about them.
    pub Vec<Expr>,
);
#[derive(Clone, Debug)]
pub enum Stmt {
    Import(String),
    Struct(String, Vec<(Rc<str>, String)>),
    Def(String, Function),
    Bind(Word, bool, String, Expr),
    Set(Word, Expr),
    If(Expr, Block, Block),
    While(Loop, Expr, Block),
    Each(Loop, Rc<str>, Expr, Block),
    For(Loop, Rc<str>, Expr, Expr, Block),
    Return(Expr),
    Break,
    Continue,
    Eval(Expr),
}
#[derive(Clone, Debug)]
pub enum Expr {
    Dict(Vec<(Rc<str>, Expr)>),
    Field(Box<Expr>, Rc<str>),
    Not(Box<Expr>),
    Lit(Value),
    Name(Word),
    Call(Word, Vec<Expr>),
    /// A function as a value, with what it takes from around it.
    Fn(Word, Vec<Expr>),
    /// A call of a value. The name is that of a variable, which may have the name of a function
    /// too, and is empty for all others.
    Apply(Box<Expr>, Word, Vec<Expr>),
    /// A value in a call for the parameter with this name. `arguments` puts it in its place.
    Named(Rc<str>, Box<Expr>),
    Array(Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Binary(Operator, Box<Expr>, Box<Expr>),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Operator {
    Calc(Op),
    Test(Test),
    And,
    Or,
}
impl Operator {
    const ALL: [(&str, Self); 13] = [
        ("+", Self::Calc(Op::Add)),
        ("-", Self::Calc(Op::Sub)),
        ("*", Self::Calc(Op::Mul)),
        ("/", Self::Calc(Op::Div)),
        ("%", Self::Calc(Op::Rem)),
        ("==", Self::Test(Test::Equal)),
        ("!=", Self::Test(Test::NotEqual)),
        ("<", Self::Test(Test::Less)),
        ("<=", Self::Test(Test::LessEqual)),
        (">", Self::Test(Test::Greater)),
        (">=", Self::Test(Test::GreaterEqual)),
        ("&&", Self::And),
        ("||", Self::Or),
    ];
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.iter().find(|x| x.0 == text).map(|x| x.1)
    }
    pub fn text(self) -> &'static str {
        Self::ALL.iter().find(|x| x.1 == self).unwrap().0
    }
}
thread_local! {
    static NAMES: RefCell<HashSet<Rc<str>>> = RefCell::default();
}
/// The text of a name. Equal names get the same one, so that programs that look for a
/// name all the time can compare addresses.
pub fn shared(name: &str) -> Rc<str> {
    NAMES.with_borrow_mut(|all| {
        if let Some(same) = all.get(name) {
            return same.clone();
        }
        let new: Rc<str> = name.into();
        all.insert(new.clone());
        new
    })
}
/// Whether a program of this thread may have such a name. No is certain, and much faster than
/// to look through the program.
pub fn may_have(name: &str) -> bool {
    NAMES.with_borrow(|all| all.contains(name))
}
pub fn may_have_any(is: impl Fn(&str) -> bool) -> bool {
    NAMES.with_borrow(|all| all.iter().any(|n| is(n)))
}
/// Gives up the names that nothing has any more. The number after each function without a
/// name is new every time a program is read, and an editor reads it after every key.
pub fn forget_names() {
    NAMES.with_borrow_mut(|all| all.retain(|n| Rc::strong_count(n) > 1))
}
#[cfg(test)]
pub fn known_names() -> usize {
    NAMES.with_borrow(HashSet::len)
}
/// The same, but only once in a while, because it looks at all of them.
fn forget_some_names() {
    thread_local! {
        static NEXT: Cell<usize> = const { Cell::new(1000) };
    }
    let count = NAMES.with_borrow(HashSet::len);
    if count >= NEXT.get() {
        forget_names();
        NEXT.set(1000 + 2 * NAMES.with_borrow(HashSet::len))
    }
}
/// One use of a name in a program, and where it was found the last time.
#[derive(Clone)]
pub struct Word {
    pub name: Rc<str>,
    pub at: Cell<usize>,
}
impl Word {
    /// Not found yet. Adding a position to it does not overflow, and is no position.
    pub const UNKNOWN: usize = usize::MAX / 2;
    /// The statement always makes a new variable.
    pub const NEW: usize = Self::UNKNOWN + 1;
    /// The same, even if there is a variable with the name around it. The parser says so.
    const OWN: usize = Self::NEW + 1;
    /// A name that a loop makes.
    pub fn own(name: &str) -> Self {
        Self {
            name: shared(name),
            at: Cell::new(Self::OWN),
        }
    }
    pub fn is_own(&self) -> bool {
        self.at.get() == Self::OWN
    }
}
impl From<&str> for Word {
    fn from(name: &str) -> Self {
        Self {
            name: shared(name),
            at: Cell::new(Self::UNKNOWN),
        }
    }
}
impl std::ops::Deref for Word {
    type Target = str;
    fn deref(&self) -> &str {
        &self.name
    }
}
impl PartialEq<str> for Word {
    fn eq(&self, other: &str) -> bool {
        *self.name == *other
    }
}
impl std::fmt::Debug for Word {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_own() {
            f.write_str("own ")?
        }
        write!(f, "{:?}", self.name)
    }
}
impl std::fmt::Display for Word {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}
/// A number that no other loop in the program has.
#[derive(Clone, Copy, Debug)]
pub struct Loop(pub usize);
impl Loop {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}
struct Parser {
    depth: usize,
    loops: usize,
    tokens: Vec<(usize, String)>,
    i: usize,
    /// The variables so far, for each block around this place.
    scopes: Vec<HashSet<Rc<str>>>,
    /// The modules of this file. Their names come before a dot.
    modules: HashSet<String>,
    /// The `enum`s so far.
    enums: HashSet<String>,
    /// The functions without a name around this place.
    inside: Vec<Inside>,
    /// Those that are done, with names that no program can write.
    lifted: Vec<(usize, Stmt)>,
}
/// Their names and types. Without a type it is empty.
type Parameters = Vec<(Rc<str>, String)>;
/// A function without a name.
struct Inside {
    /// How many of the scopes are around it.
    outside: usize,
    /// The variables around it that it uses.
    takes: Vec<Rc<str>>,
}
/// What `for a, b in all` goes through, and what `a` and `b` are for one item of that. No
/// program can write these names.
pub const PAIRS: &str = "$pairs";
pub const PAIR_KEY: &str = "$key";
pub const PAIR_VALUE: &str = "$value";
/// What `match` asks: whether a value of an `enum` is this case, what a part of it is, and
/// what to say when it is none of the cases. `AS_CASE` is only there until `names::settle`.
pub const IS_CASE: &str = "$is";
pub const PART: &str = "$part";
pub const MISSED: &str = "$missed";
pub const AS_CASE: &str = "$as";
/// The `enum` and the case that the name of a struct stands for. No program can write it.
pub fn case_of(n: &str) -> Option<(&str, &str)> {
    n.split_once("::")
}
/// What a function without a name is called. No other has the same.
pub fn new_name(parameters: &[&str]) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("fn({})#{id}", parameters.join(", "))
}
/// These look at how their arguments are written, so a variable never stands for them.
pub fn looks_at_arguments(n: &str) -> bool {
    matches!(
        n,
        "window" | "window_test" | "serve" | "serve_n" | "parallel_map" | "attempt" | "csv_rows"
    )
}
/// These call the function that their last argument names.
pub fn knows_by_name(n: &str) -> bool {
    looks_at_arguments(n) && !matches!(n, "attempt" | "csv_rows")
}
/// How strongly an operator holds what is next to it.
fn binding(op: &str) -> Option<u8> {
    Some(match op {
        "||" => 1,
        "&&" => 2,
        "==" | "!=" => 3,
        "<" | ">" | "<=" | ">=" => 4,
        "+" | "-" => 5,
        "*" | "/" | "%" | "@" => 6,
        _ => return None,
    })
}
pub fn name_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}
// XID_Continue adds the marks that Thai and other scripts write inside a word.
fn name_part(c: char) -> bool {
    name_start(c) || unicode_ident::is_xid_continue(c)
}
/// How many bytes at the start of `s` belong to a name.
fn name_length(s: &str) -> usize {
    let plain = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
    let length = s.bytes().take_while(plain).count();
    match s.as_bytes().get(length) {
        Some(b) if !b.is_ascii() => s.find(|c| !name_part(c)).unwrap_or(s.len()),
        _ => length,
    }
}
fn digits(s: &str) -> usize {
    s.bytes().take_while(u8::is_ascii_digit).count()
}
/// How many bytes at the start of `s` are a number like `10`, `0.5` or `1e-3`.
fn number_length(s: &str) -> usize {
    let mut length = digits(s);
    if s[length..].starts_with('.') && digits(&s[length + 1..]) > 0 {
        length += 1 + digits(&s[length + 1..])
    }
    if s[length..].starts_with(['e', 'E']) {
        length += 1;
        if s[length..].starts_with(['+', '-']) {
            length += 1
        }
        length += digits(&s[length..])
    }
    length
}
/// Some editors on Windows put this invisible mark at the start of a file.
pub fn unmarked(src: &str) -> &str {
    src.strip_prefix('\u{feff}').unwrap_or(src)
}
pub fn lex(src: &str) -> R<Vec<(usize, String)>> {
    let mut tokens = Vec::with_capacity(src.len() / 6);
    let mut last_line = 1;
    for (n, line) in unmarked(src).lines().enumerate() {
        last_line = n + 1;
        let wrong = |e: &str| format!("line {}: {e}", n + 1);
        let mut rest = line;
        while let Some(c) = rest.chars().next() {
            if c.is_whitespace() {
                rest = &rest[c.len_utf8()..];
                continue;
            }
            if c == '#' || rest.starts_with("//") {
                break;
            }
            let length = if name_start(c) {
                name_length(rest)
            } else if rest.starts_with("0x") || rest.starts_with("0b") {
                let base = if rest.starts_with("0x") { 16 } else { 2 };
                let after = &rest[2..];
                let digit = |b: &u8| char::from(*b).is_digit(base);
                let length = after.bytes().take_while(digit).count();
                if length == 0 || after[length..].starts_with(name_part) {
                    return Err(wrong("expected digits like 0xff or 0b101"));
                }
                2 + length
            } else if c.is_ascii_digit() {
                number_length(rest)
            } else if c == '"' {
                let mut s = String::from('"');
                let mut it = rest[1..].chars();
                loop {
                    match it.next() {
                        Some('"') => break,
                        Some('\\') => s.push(match it.next() {
                            Some('n') => '\n',
                            Some('r') => '\r',
                            Some('t') => '\t',
                            Some(x @ ('"' | '\\')) => x,
                            _ => return Err(wrong("invalid escape")),
                        }),
                        Some(x) => s.push(x),
                        None => return Err(wrong("unclosed string")),
                    }
                }
                rest = it.as_str();
                tokens.push((n + 1, s));
                continue;
            } else {
                match rest.as_bytes() {
                    [
                        b'+' | b'-' | b'*' | b'/' | b'<' | b'>' | b'=' | b'!',
                        b'=',
                        ..,
                    ]
                    | [b'-', b'>', ..]
                    | [b'.', b'.', ..]
                    | [b'&', b'&', ..]
                    | [b'|', b'|' | b'>', ..] => 2,
                    _ => c.len_utf8(),
                }
            };
            tokens.push((n + 1, rest[..length].to_owned()));
            rest = &rest[length..]
        }
    }
    tokens.push((last_line, String::new()));
    Ok(tokens)
}
/// Whether a bracket still waits for the one that closes it.
pub fn is_open(src: &str) -> bool {
    let count = |all: [&str; 3], tokens: &[(usize, String)]| {
        let one = |t: &&(usize, String)| all.contains(&t.1.as_str());
        tokens.iter().filter(one).count()
    };
    lex(src).is_ok_and(|t| count(["(", "[", "{"], &t) > count([")", "]", "}"], &t))
}
pub fn parse(src: &str) -> R<Block> {
    parse_after(src, HashSet::default())
}
/// The same for a program that goes on after others, which made some variables.
pub fn parse_after(src: &str, known: HashSet<Rc<str>>) -> R<Block> {
    forget_some_names();
    let tokens = lex(src)?;
    let imports = tokens.windows(2);
    let imports = imports.filter(|t| matches!(t[0].1.as_str(), "import" | "use"));
    let modules = imports.map(|t| t[1].1.clone()).collect();
    let mut p = Parser {
        tokens,
        modules,
        enums: HashSet::default(),
        i: 0,
        depth: 0,
        loops: 0,
        scopes: vec![known],
        inside: vec![],
        lifted: vec![],
    };
    p.block(false)
        .map_err(|e| format!("line {}: {e}", p.line()))
}
impl Parser {
    fn line(&self) -> usize {
        self.tokens[self.i].0
    }
    fn peek(&self) -> &str {
        &self.tokens[self.i].1
    }
    fn pop(&mut self) -> String {
        let x = std::mem::take(&mut self.tokens[self.i].1);
        if !x.is_empty() {
            self.i += 1
        }
        x
    }
    fn take(&mut self, s: &str) -> bool {
        if self.peek() == s {
            if !s.is_empty() {
                self.i += 1;
            }
            true
        } else {
            false
        }
    }
    fn need(&mut self, s: &str) -> R<()> {
        if self.take(s) {
            Ok(())
        } else {
            Err(match self.unclosed() {
                Some((close, line)) if close == s && line != self.line() => {
                    format!(
                        "expected '{s}', opened at line {line}, found '{}'",
                        self.peek()
                    )
                }
                _ => format!("expected '{s}', found '{}'", self.peek()),
            })
        }
    }
    // The innermost bracket still open here. Only errors pay for this scan.
    fn unclosed(&self) -> Option<(&'static str, usize)> {
        let mut closed = 0;
        for (line, token) in self.tokens[..self.i].iter().rev() {
            let close = match token.as_str() {
                ")" | "]" | "}" => {
                    closed += 1;
                    continue;
                }
                "(" => ")",
                "[" => "]",
                "{" => "}",
                _ => continue,
            };
            if closed == 0 {
                return Some((close, *line));
            }
            closed -= 1;
        }
        None
    }
    fn name(&mut self) -> R<String> {
        if let word @ ("break" | "continue") = self.peek() {
            return Err(format!("'{word}' is a reserved word, choose another name"));
        }
        if self.peek().starts_with(name_start)
            && !matches!(
                self.peek(),
                "true"
                    | "false"
                    | "fn"
                    | "return"
                    | "if"
                    | "for"
                    | "var"
                    | "else"
                    | "in"
                    | "while"
                    | "import"
                    | "struct"
                    | "use"
            )
        {
            Ok(self.pop())
        } else {
            Err("expected identifier".into())
        }
    }
    /// The rest of `square.area`, `Shape.Circle` or `square.Shape.Circle` after the first name,
    /// unless that is a variable.
    fn of_module(&mut self, n: String) -> R<String> {
        if self.peek() != "." || self.uses(&n) {
            return Ok(n);
        }
        self.pop();
        let module = self.modules.contains(&n);
        let n = format!("{n}.{}", self.name()?);
        if module && self.take(".") {
            return Ok(format!("{n}.{}", self.name()?));
        }
        Ok(n)
    }
    /// Whether a variable has the name. A function without a name then takes its value along.
    fn uses(&mut self, name: &str) -> bool {
        let Some(at) = self.scopes.iter().rposition(|all| all.contains(name)) else {
            return false;
        };
        for f in self.inside.iter_mut().filter(|f| at < f.outside) {
            if !f.takes.iter().any(|x| **x == *name) {
                f.takes.push(shared(name))
            }
        }
        true
    }
    /// A function without a name only has copies of the variables around it.
    fn changes(&self, name: &str) -> R<()> {
        let at = self.scopes.iter().rposition(|all| all.contains(name));
        match (at, self.inside.last()) {
            (Some(at), Some(f)) if at < f.outside => Err(format!(
                "'{name}' is outside of this function, which cannot change it"
            )),
            _ => Ok(()),
        }
    }
    /// What a name means that nothing is called with.
    fn named(&mut self, name: &str) -> Expr {
        if self.uses(name) {
            Expr::Name(name.into())
        } else {
            Expr::Fn(name.into(), vec![])
        }
    }
    /// The parameters with their types, and what the last ones are without a value.
    fn parameters(&mut self) -> R<(Parameters, Vec<Expr>)> {
        self.need("(")?;
        let (mut args, mut given) = (vec![], vec![]);
        while !self.take(")") {
            let a = shared(&self.name()?);
            let ty = if self.take(":") {
                self.ty()?
            } else {
                String::new()
            };
            if args.iter().any(|(x, _)| x == &a) {
                return Err("duplicate parameter".into());
            }
            if self.take("=") {
                let x = self.expr(0)?;
                if !x.is_constant() {
                    return Err(format!(
                        "the value for '{a}' must be a constant, such as 10, \"text\" or []"
                    ));
                }
                given.push(x)
            } else if !given.is_empty() {
                return Err(format!(
                    "'{a}' needs a value too, because the parameter before it has one"
                ));
            }
            args.push((a, ty));
            if !self.take(",") {
                self.need(")")?;
                break;
            }
        }
        Ok((args, given))
    }
    /// What comes after the parameters of a function.
    fn result(&mut self) -> R<(String, Block)> {
        let ty = if self.take("->") {
            self.ty()?
        } else {
            String::new()
        };
        let body = if self.take("=") {
            vec![(self.line(), Stmt::Return(self.expr(0)?))]
        } else {
            self.body()?
        };
        Ok((ty, body))
    }
    /// `fn(x) = x * 2` becomes a function like all others. The variables around it that it uses
    /// are its first parameters.
    fn without_name(&mut self) -> R<Expr> {
        let line = self.line();
        self.need("fn")?;
        let (args, given) = self.parameters()?;
        self.inside.push(Inside {
            outside: self.scopes.len(),
            takes: vec![],
        });
        let own = args.iter().map(|(a, _)| a.clone()).collect();
        self.scopes.push(own);
        let loops = std::mem::take(&mut self.loops);
        let result = self.result();
        self.loops = loops;
        let (ty, body) = result?;
        self.scopes.pop();
        let takes = self.inside.pop().expect("this function").takes;
        let names: Vec<_> = args.iter().map(|(a, _)| &**a).collect();
        let name = new_name(&names);
        let taken = takes.iter().map(|n| (n.clone(), String::new()));
        let all = taken.chain(args).collect();
        let f = Function(all, ty, body, None, given);
        self.lifted.push((line, Stmt::Def(name.clone(), f)));
        let takes = takes.iter().map(|n| Expr::Name((&**n).into())).collect();
        Ok(Expr::Fn(name.as_str().into(), takes))
    }
    fn own_type(&mut self) -> R<String> {
        let n = self.name()?;
        match self.modules.contains(&n) && self.take(".") {
            true => Ok(format!("{n}.{}", self.name()?)),
            false => Ok(n),
        }
    }
    fn ty(&mut self) -> R<String> {
        if self.take("fn") {
            return Ok("fn".into());
        }
        let mut ty = self.own_type()?;
        if matches!(ty.as_str(), "Array" | "Dict") && self.take("<") {
            let elem = if self.take("fn") {
                "fn".into()
            } else {
                self.own_type()?
            };
            if self.peek() == ">=" {
                self.tokens[self.i].1 = "=".into()
            } else {
                self.need(">")?
            }
            ty = format!("{ty}<{elem}>");
        }
        Ok(ty)
    }
    fn body(&mut self) -> R<Block> {
        self.need("{")?;
        self.enter()?;
        self.scopes.push(HashSet::default());
        let result = self.block(true);
        self.scopes.pop();
        self.depth -= 1;
        result
    }
    fn looped(&mut self, items: &[&Rc<str>]) -> R<Block> {
        self.loops += 1;
        self.scopes.push(items.iter().map(|&n| n.clone()).collect());
        let result = self.body();
        self.scopes.pop();
        self.loops -= 1;
        result
    }
    /// `for i, x in xs { ... }` counts the items of an Array, and `for key, value in d { ... }`
    /// goes through a Dict from a to z. Only the program knows which of both it is.
    fn pairs(&mut self, line: usize, a: &Rc<str>, b: &Rc<str>, source: Expr) -> R<Stmt> {
        if a == b {
            return Err(format!("duplicate variable '{a}'"));
        }
        if self.peek() == ".." {
            return Err(format!(
                "numbers have no '{b}', write for {a} in 0..3 {{ ... }}"
            ));
        }
        // No other loop around has the same place.
        let id = self.i;
        let [all, item, count] = ["all", "item", "count"].map(|n| format!("${n}{id}"));
        let name = |n: &str| Expr::Name(n.into());
        let call = |n: &str, args: &[&str]| {
            let args = args.iter().map(|&n| name(n)).collect();
            Expr::Call(n.into(), args)
        };
        let int = |n| Expr::Lit(Value::Int(n));
        let own = |n: &str, e| (line, Stmt::Bind(Word::own(n), false, String::new(), e));
        let start = Stmt::Bind(count.as_str().into(), true, String::new(), int(-1));
        let next = Operator::Calc(Op::Add);
        let next = Expr::Binary(next, Box::new(name(&count)), Box::new(int(1)));
        let next = (line, Stmt::Set(count.as_str().into(), next));
        let body = self.looped(&[a, b])?;
        let around = |first, item, source, before: Vec<_>| {
            let each = Stmt::Each(Loop::new(), item, source, [before, body].concat());
            let all: Block = [first, vec![(line, start), (line, each)]].concat();
            Stmt::If(Expr::Lit(Value::Bool(true)), all, vec![])
        };
        // A file is read row by row, and has no more than one kind of rows.
        if source.csv_path()?.is_some() {
            let before = vec![next, own(a, name(&count))];
            return Ok(around(vec![], b.clone(), source, before));
        }
        let before = vec![
            next,
            own(a, call(PAIR_KEY, &[&all, &item, &count])),
            own(b, call(PAIR_VALUE, &[&all, &item])),
        ];
        let first = vec![own(&all, source)];
        Ok(around(first, shared(&item), call(PAIRS, &[&all]), before))
    }
    // `else if` is an `if` alone in the else block, so scopes, return checks and
    // both backends need no extra rule. Each link counts toward the nesting limit.
    fn conditional(&mut self) -> R<Stmt> {
        let test = self.expr(0)?;
        let yes = self.body()?;
        let line = self.line();
        let no = if !self.take("else") {
            let next = &self.tokens[(self.i + 1).min(self.tokens.len() - 1)];
            if matches!(self.peek(), "elif" | "elseif")
                && (self.tokens[self.i - 1].0 == line
                    || (next.0 == line
                        && (next
                            .1
                            .starts_with(|c: char| name_start(c) || c.is_ascii_digit())
                            || next.1 == "!")))
            {
                return Err(format!("expected 'else if', found '{}'", self.peek()));
            }
            vec![]
        } else if self.peek() == "if" {
            let line = self.line();
            self.take("if");
            self.enter()?;
            let chained = self.conditional();
            self.depth -= 1;
            vec![(line, chained?)]
        } else {
            self.body()?
        };
        Ok(Stmt::If(test, yes, no))
    }
    /// `enum Shape { Circle(r: Float64), Empty }`. Each case is a struct of its own.
    fn cases(&mut self, line: usize) -> R<Block> {
        let n = self.name()?;
        if check::built_in_type(&n) {
            return Err(format!("'{n}' is a built-in type, choose another name"));
        }
        if !self.enums.insert(n.clone()) {
            return Err(format!("duplicate enum '{n}'"));
        }
        self.need("{")?;
        let mut all: Block = vec![];
        while !self.take("}") {
            let case = self.name()?;
            if check::reserved(&case) {
                return Err(check::built_in(&case));
            }
            let whole = format!("{n}::{case}");
            if all
                .iter()
                .any(|(_, s)| matches!(s, Stmt::Struct(x, _) if *x == whole))
            {
                return Err(format!("duplicate case '{case}'"));
            }
            let mut fields = vec![];
            if self.take("(") {
                while !self.take(")") {
                    let key = self.name()?;
                    if fields.iter().any(|(k, _): &(Rc<str>, _)| **k == *key) {
                        return Err("duplicate field".into());
                    }
                    self.need(":")?;
                    fields.push((shared(&key), self.ty()?));
                    if !self.take(",") {
                        self.need(")")?;
                        break;
                    }
                }
            }
            all.push((line, Stmt::Struct(whole, fields)));
            self.take(",");
        }
        if all.is_empty() {
            return Err(format!("enum {n} needs a case, such as Empty"));
        }
        Ok(all)
    }
    /// Whether this is `match x { ... }` and not a variable or function with that name.
    fn matches(&self) -> bool {
        let line = self.line();
        let mut open = 0;
        let mut last = "";
        let rest = self.tokens[self.i + 1..].iter();
        for (_, t) in rest.take_while(|t| t.0 == line) {
            match t.as_str() {
                "{" if open == 0 => {
                    return last == ")" || last == "]" || last.starts_with(name_start) || {
                        last.starts_with(|c: char| c == '"' || c.is_ascii_digit())
                    };
                }
                "=" if open == 0 => return false,
                "(" | "[" | "{" => open += 1,
                ")" | "]" | "}" => open -= 1,
                _ => {}
            }
            last = t
        }
        false
    }
    /// `match` becomes one `if` after another. `names::settle` knows what the cases are.
    fn matching(&mut self, line: usize) -> R<Stmt> {
        let id = self.i;
        let (all, case) = (format!("$match{id}"), format!("$case{id}"));
        let value = self.expr(0)?;
        self.need("{")?;
        self.enter()?;
        let name = |n: &str| Expr::Name(n.into());
        let whole = |n: &str| Expr::Fn(n.into(), vec![]);
        let int = |n: i64| Expr::Lit(Value::Int(n));
        let own = |n: &str, e| Stmt::Bind(Word::own(n), false, String::new(), e);
        let (mut arms, mut seen) = (vec![], vec![]);
        let mut rest = None;
        while !self.take("}") {
            let line = self.line();
            if self.take("else") {
                rest = Some(self.body()?);
                self.need("}")?;
                break;
            }
            let (mut test, mut first) = (None, vec![]);
            let mut given = HashSet::default();
            loop {
                let mut n = self.name()?;
                while self.take(".") {
                    n = format!("{n}.{}", self.name()?)
                }
                if seen.contains(&n) {
                    return Err(format!("'{n}' is there already"));
                }
                let mut count = -1;
                if self.take("(") {
                    first.push((
                        line,
                        own(&case, {
                            let args = vec![name(&all), whole(&n)];
                            Expr::Call(AS_CASE.into(), args)
                        }),
                    ));
                    count = 0;
                    while !self.take(")") {
                        let part = self.name()?;
                        if part != "_" {
                            if !given.insert(shared(&part)) {
                                return Err(format!("duplicate variable '{part}'"));
                            }
                            let args = vec![name(&case), whole(&n), int(count)];
                            first.push((line, own(&part, Expr::Call(PART.into(), args))))
                        }
                        count += 1;
                        if !self.take(",") {
                            self.need(")")?;
                            break;
                        }
                    }
                }
                let is = Expr::Call(IS_CASE.into(), vec![name(&all), whole(&n), int(count)]);
                seen.push(n);
                let several = test.is_some();
                test = Some(match test.take() {
                    None => is,
                    Some(test) => Expr::Binary(Operator::Or, Box::new(test), Box::new(is)),
                });
                let more = self.take(",");
                if (several || more) && count >= 0 {
                    return Err(
                        "cases that share a block have no values, write only their names".into(),
                    );
                }
                if !more {
                    break;
                }
            }
            self.scopes.push(given);
            let body = self.body();
            self.scopes.pop();
            arms.push((line, test.expect("a case"), [first, body?].concat()))
        }
        self.depth -= 1;
        if arms.is_empty() {
            return Err("match needs a case, such as Empty { ... }".into());
        }
        let args = std::iter::once(name(&all)).chain(seen.iter().map(|n| whole(n)));
        let missed = Expr::Call(MISSED.into(), args.collect());
        let mut rest = rest.unwrap_or_else(|| vec![(line, Stmt::Eval(missed))]);
        for (line, test, body) in arms.into_iter().rev() {
            rest = vec![(line, Stmt::If(test, body, rest))]
        }
        rest.insert(0, (line, own(&all, value)));
        Ok(Stmt::If(Expr::Lit(Value::Bool(true)), rest, vec![]))
    }
    fn block(&mut self, nested: bool) -> R<Block> {
        let mut b = vec![];
        while self.peek() != "" && self.peek() != "}" {
            let line = self.line();
            let s = if self.take("import") || self.take("use") {
                if nested {
                    return Err("imports must be top level".into());
                }
                Stmt::Import(self.name()?)
            } else if self.take("struct") {
                if nested {
                    return Err("structs must be top level".into());
                }
                let n = self.name()?;
                self.need("{")?;
                let mut fields = vec![];
                while !self.take("}") {
                    let key = self.name()?;
                    if fields.iter().any(|(k, _): &(Rc<str>, _)| **k == *key) {
                        return Err("duplicate field".into());
                    }
                    self.need(":")?;
                    fields.push((shared(&key), self.ty()?));
                    self.take(",");
                }
                Stmt::Struct(n, fields)
            } else if self.peek() == "enum"
                && self.tokens[self.i + 1].1.starts_with(name_start)
                && self.tokens[self.i + 2].1 == "{"
            {
                self.pop();
                if nested {
                    return Err("enums must be top level".into());
                }
                let mut all = self.cases(line)?;
                let (_, last) = all.pop().expect("a case");
                b.append(&mut all);
                last
            } else if self.peek() == "match" && self.matches() {
                self.pop();
                self.matching(line)?
            } else if self.peek() == "fn" && self.tokens[self.i + 1].1 != "(" {
                self.take("fn");
                if nested {
                    return Err("functions must be top level".into());
                }
                let name = self.name()?;
                let (args, given) = self.parameters()?;
                // Only its parameters: a function does not see the variables outside.
                let own = args.iter().map(|(a, _)| a.clone()).collect();
                let outer = std::mem::replace(&mut self.scopes, vec![own]);
                let (ty, body) = self.result()?;
                self.scopes = outer;
                Stmt::Def(name, Function(args, ty, body, None, given))
            } else if self.take("if") {
                self.conditional()?
            } else if self.take("while") {
                Stmt::While(Loop::new(), self.expr(0)?, self.looped(&[])?)
            } else if self.take("for") {
                let name = shared(&self.name()?);
                let second = match self.take(",") {
                    true => Some(shared(&self.name()?)),
                    false => None,
                };
                self.need("in")?;
                let a = self.expr(0)?;
                if let Some(second) = second {
                    self.pairs(line, &name, &second, a)?
                } else if self.take("..") {
                    let (end, body) = (self.expr(0)?, self.looped(&[&name])?);
                    Stmt::For(Loop::new(), name, a, end, body)
                } else {
                    let body = self.looped(&[&name])?;
                    Stmt::Each(Loop::new(), name, a, body)
                }
            } else if self.take("return") {
                Stmt::Return(self.expr(0)?)
            } else if self.peek() == "var"
                || matches!(
                    self.tokens[self.i + 1].1.as_str(),
                    "=" | ":" | "+=" | "-=" | "*=" | "/="
                )
            {
                let mutable = self.take("var");
                let name = Word::from(self.name()?.as_str());
                if !mutable && matches!(self.peek(), "+=" | "-=" | "*=" | "/=") {
                    self.changes(&name)?;
                    let op = Operator::parse(&self.pop()[..1]).ok_or("invalid operator")?;
                    Stmt::Set(
                        name.clone(),
                        Expr::Binary(op, Box::new(Expr::Name(name)), Box::new(self.expr(0)?)),
                    )
                } else {
                    let ty = if self.take(":") {
                        self.ty()?
                    } else {
                        String::new()
                    };
                    if !mutable && ty.is_empty() {
                        self.changes(&name)?
                    }
                    self.need("=")?;
                    let x = self.expr(0)?;
                    let scope = self.scopes.last_mut().expect("a block");
                    scope.insert(name.name.clone());
                    Stmt::Bind(name, mutable, ty, x)
                }
            } else if self.sets_item() {
                self.set_item(line)?
            } else if matches!(self.peek(), "break" | "continue") {
                if self.loops == 0 {
                    return Err(format!("{} outside a loop", self.peek()));
                }
                if self.pop() == "break" {
                    Stmt::Break
                } else {
                    Stmt::Continue
                }
            } else {
                Stmt::Eval(self.expr(0)?)
            };
            if !self.take(";")
                && !matches!(self.peek(), "" | "}")
                && self.tokens[self.i - 1].0 == self.line()
                && self.tokens[self.i - 1].1 != "}"
            {
                return Err("expected newline or ';'".into());
            }
            if !nested {
                b.append(&mut self.lifted)
            }
            b.push((line, s))
        }
        if nested {
            self.need("}")?
        } else if self.peek() == "}" {
            return Err("unexpected '}'".into());
        }
        Ok(b)
    }
    /// Whether a statement like `xs[i] = 5` or `grid[y][x] += 1` comes.
    fn sets_item(&self) -> bool {
        let word = |i: usize| self.tokens.get(i).map_or("", |t| t.1.as_str());
        let mut i = self.i + 1;
        if word(i) != "[" || !word(self.i).starts_with(name_start) {
            return false;
        }
        while word(i) == "[" {
            let mut depth = 0;
            loop {
                match word(i) {
                    "[" => depth += 1,
                    "]" => depth -= 1,
                    "" => return false,
                    _ => (),
                }
                i += 1;
                if depth == 0 {
                    break;
                }
            }
        }
        matches!(word(i), "=" | "+=" | "-=" | "*=" | "/=")
    }
    /// `xs[i] = v` gives the variable a new value in which one place is different, like
    /// `xs = set_at(xs, i, v)` does for an Array and `d = put(d, k, v)` for a Dict.
    fn set_item(&mut self, line: usize) -> R<Stmt> {
        const MOST: usize = 8;
        let name = Word::from(self.name()?.as_str());
        self.changes(&name)?;
        let mut places = vec![];
        while self.take("[") {
            if places.len() == MOST {
                return Err(format!("expected at most {MOST} places in one change"));
            }
            places.push(self.expr(0)?);
            self.need("]")?
        }
        let op = self.pop();
        let mut x = self.expr(0)?;
        // What the program needs twice is worked out once.
        let twice = places.len() - usize::from(op == "=");
        let mut first = vec![];
        for (i, place) in places[..twice].iter_mut().enumerate() {
            if !place.is_simple() {
                let known = Word::from(format!("${i}").as_str());
                let e = std::mem::replace(place, Expr::Name(known.clone()));
                first.push((line, Stmt::Bind(known, false, String::new(), e)))
            }
        }
        // The value before the change of what has the last place, and of all around it.
        let mut around = vec![Expr::Name(name.clone())];
        for place in &places[..twice] {
            let all = around.last().expect("the variable").clone();
            around.push(Expr::Index(Box::new(all), Box::new(place.clone())))
        }
        if op != "=" {
            let op = Operator::parse(&op[..1]).ok_or("invalid operator")?;
            let old = around.pop().expect("the old value");
            x = Expr::Binary(op, Box::new(old), Box::new(x))
        }
        for (all, place) in around.into_iter().zip(places).rev() {
            x = Expr::Call(SET_ITEM.into(), vec![all, place, x])
        }
        let set = Stmt::Set(name, x);
        Ok(if first.is_empty() {
            set
        } else {
            first.push((line, set));
            Stmt::If(Expr::Lit(Value::Bool(true)), first, vec![])
        })
    }
    fn arguments(&mut self, n: &str, offset: usize) -> R<Vec<Expr>> {
        if n != "train" {
            let mut args = vec![];
            while !self.take(")") {
                if self.tokens.get(self.i + 1).is_some_and(|t| t.1 == "=") {
                    let key = shared(&self.name()?);
                    let twice = |x: &Expr| matches!(x, Expr::Named(k, _) if *k == key);
                    if args.iter().any(twice) {
                        return Err(format!("'{key}' has a value already"));
                    }
                    self.need("=")?;
                    args.push(Expr::Named(key, Box::new(self.expr(0)?)))
                } else if let Some(Expr::Named(k, _)) = args.last() {
                    return Err(format!("a value without a name comes after '{k} ='"));
                } else {
                    args.push(self.expr(0)?)
                }
                if !self.take(",") {
                    self.need(")")?;
                    break;
                }
            }
            // These know the function by its name.
            if knows_by_name(n)
                && let Some(Expr::Fn(f, taken)) = args.last()
                && taken.is_empty()
            {
                let f = Expr::Name(f.clone());
                args.pop();
                args.push(f)
            }
            return Ok(args);
        }
        let mut args = vec![];
        let mut options = vec![];
        while !self.take(")") {
            if self.tokens.get(self.i + 1).is_some_and(|t| t.1 == "=") {
                if args.len() + offset != 3 {
                    return Err("expected train(model, inputs, targets, options...)".into());
                }
                let key = self.name()?;
                if options.iter().any(|(k, _): &(Rc<str>, _)| **k == *key) {
                    return Err(format!("duplicate training option '{key}'"));
                }
                self.need("=")?;
                options.push((shared(&key), self.expr(0)?))
            } else {
                if !options.is_empty() {
                    return Err("positional argument after training option".into());
                }
                args.push(self.expr(0)?);
            }
            if !self.take(",") {
                self.need(")")?;
                break;
            }
        }
        if !options.is_empty() {
            args.push(Expr::Dict(options))
        }
        Ok(args)
    }
    fn list(&mut self, end: &str) -> R<Vec<Expr>> {
        let mut v = vec![];
        while !self.take(end) {
            v.push(self.expr(0)?);
            if !self.take(",") {
                self.need(end)?;
                break;
            }
        }
        Ok(v)
    }
    fn enter(&mut self) -> R<()> {
        if self.depth >= 64 {
            return Err("syntax nesting exceeds 64 levels".into());
        }
        self.depth += 1;
        Ok(())
    }
    fn expr(&mut self, min: u8) -> R<Expr> {
        self.enter()?;
        let result = self.inner(min);
        self.depth -= 1;
        result
    }
    fn column_name(&mut self) -> R<Expr> {
        let name = if self.peek().starts_with('"') {
            self.pop()[1..].to_string()
        } else {
            self.name()?
        };
        Ok(Expr::Lit(Value::String(name.into())))
    }
    fn pipe(&mut self, input: Expr) -> R<Expr> {
        let op = self.name()?;
        let op = self.of_module(op)?;
        self.need("(")?;
        let mut args = vec![input];
        match op.as_str() {
            "inner_join" | "left_join" | "semi_join" | "anti_join" => {
                args.push(self.expr(0)?);
                self.need(",")?;
                let mut keys = vec![self.column_name()?];
                while self.take(",") {
                    keys.push(self.column_name()?);
                }
                args.push(Expr::Array(keys));
            }
            "drop_na" => args.push(self.column_name()?),
            "fill_na" => {
                args.push(self.column_name()?);
                self.need(",")?;
                args.push(self.expr(0)?);
            }
            "select" | "group_by" => {
                let mut cols = vec![self.column_name()?];
                while self.take(",") {
                    cols.push(self.column_name()?);
                }
                if op == "group_by" && cols.len() == 1 {
                    args.push(cols.remove(0))
                } else {
                    args.push(Expr::Array(cols));
                }
            }
            "arrange" => {
                let mut cols = vec![];
                loop {
                    if self.peek() == "order" && self.tokens[self.i + 1].1 == "=" {
                        self.i += 2;
                        // No column has a name without letters.
                        let mark = Expr::Lit(Value::String("".into()));
                        cols.push(Expr::Array(vec![mark, self.expr(0)?]));
                        break;
                    }
                    // `desc(price)` sorts from high to low. `desc` alone is a column.
                    let col = self.column_name()?;
                    cols.push(
                        if matches!(&col, Expr::Lit(Value::String(s)) if s.as_str() == "desc")
                            && self.take("(")
                        {
                            let col = self.column_name()?;
                            self.need(")")?;
                            Expr::Array(vec![col])
                        } else {
                            col
                        },
                    );
                    if !self.take(",") {
                        break;
                    }
                }
                args.push(if cols.len() == 1 && matches!(cols[0], Expr::Lit(_)) {
                    cols.remove(0)
                } else {
                    Expr::Array(cols)
                })
            }
            // A function for an array, or a comparison for a table.
            "filter" if self.peek() == "fn" && self.tokens[self.i + 1].1 == "(" => {
                args.push(self.expr(0)?)
            }
            "filter" => args.extend(self.condition()?),
            "mutate" => {
                args.push(self.column_name()?);
                self.need("=")?;
                args.extend(self.calculation()?)
            }
            "summarize" => {
                let mut fields = Vec::new();
                loop {
                    let alias = self.column_name()?;
                    self.need("=")?;
                    let fun = self.name()?;
                    if !matches!(fun.as_str(), "count" | "sum" | "mean" | "min" | "max") {
                        return Err(format!(
                            "unknown aggregation '{fun}', use count, sum, mean, min or max"
                        ));
                    }
                    self.need("(")?;
                    let key = if fun == "count" {
                        Expr::Lit(Value::String("".into()))
                    } else {
                        self.column_name()?
                    };
                    self.need(")")?;
                    fields.push(Expr::Array(vec![
                        alias,
                        Expr::Lit(Value::String(fun.into())),
                        key,
                    ]));
                    if !self.take(",") {
                        break;
                    }
                }
                args.push(Expr::Array(fields))
            }
            _ => {
                args.extend(self.arguments(&op, 1)?);
                return Ok(Expr::Call(op.as_str().into(), args));
            }
        }
        self.need(")")?;
        Ok(Expr::Call(op.as_str().into(), args))
    }
    fn inner(&mut self, min: u8) -> R<Expr> {
        let mut a = if self.take("{") {
            let mut entries = vec![];
            while !self.take("}") {
                if !self.peek().starts_with('"') {
                    return Err("expected string key".into());
                }
                let key = self.pop()[1..].to_owned();
                self.need(":")?;
                entries.push((shared(&key), self.expr(0)?));
                if !self.take(",") {
                    self.need("}")?;
                    break;
                }
            }
            Expr::Dict(entries)
        } else if self.take("(") {
            let e = self.expr(0)?;
            self.need(")")?;
            e
        } else if self.take("[") {
            Expr::Array(self.list("]")?)
        } else if self.take("!") {
            Expr::Not(Box::new(self.expr(7)?))
        } else if self.take("-") {
            Expr::Binary(
                Operator::Calc(Op::Sub),
                Box::new(Expr::Lit(Value::Int(0))),
                Box::new(self.expr(7)?),
            )
        } else if self.peek() == "f"
            && self.tokens[self.i + 1].0 == self.line()
            && self.tokens[self.i + 1].1.starts_with('"')
        {
            self.i += 1;
            let text = self.peek()[1..].to_owned();
            let formatted = self.interpolate(&text)?;
            self.i += 1;
            formatted
        } else if self.peek().starts_with('"') {
            let mut raw = self.pop();
            raw.remove(0);
            Expr::Lit(Value::String(raw.into()))
        } else if self.peek().starts_with(|c: char| c.is_ascii_digit()) {
            let raw = self.pop();
            let digits = match raw.get(..2) {
                Some("0x") => Some(16),
                Some("0b") => Some(2),
                _ => None,
            };
            if let Some(kind) = digits {
                let x = i64::from_str_radix(&raw[2..], kind);
                let most = "an Int has room for 0x7fffffffffffffff at most";
                Expr::Lit(Value::Int(x.map_err(|_| most)?))
            } else if raw.contains(['.', 'e', 'E']) {
                Expr::Lit(Value::F64(raw.parse().map_err(|_| "invalid float")?))
            } else {
                Expr::Lit(Value::Int(raw.parse().map_err(|_| "integer out of range")?))
            }
        } else if matches!(self.peek(), "true" | "false") {
            Expr::Lit(Value::Bool(self.pop() == "true"))
        } else if self.peek().is_empty()
            && let Some((close, _)) = self.unclosed()
        {
            // The file ended inside a bracket, e.g. after a trailing operator.
            self.need(close)?;
            unreachable!()
        } else {
            if self.peek() == "fn" && self.tokens[self.i + 1].1 == "(" {
                self.without_name()?
            } else {
                let n = self.name()?;
                let n = self.of_module(n)?;
                if self.take("(") {
                    let args = self.arguments(&n, 0)?;
                    if !looks_at_arguments(&n) && self.uses(&n) {
                        let f = Expr::Name(n.as_str().into());
                        Expr::Apply(Box::new(f), n.as_str().into(), args)
                    } else {
                        Expr::Call(n.as_str().into(), args)
                    }
                } else {
                    self.named(&n)
                }
            }
        };
        let mut links = 0;
        loop {
            if links >= 128 {
                return Err("expression too long, split it into variables".into());
            }
            links += 1;
            if self.take(".") {
                a = Expr::Field(Box::new(a), shared(&self.name()?));
                continue;
            }
            if self.take("[") {
                a = Expr::Index(Box::new(a), Box::new(self.expr(0)?));
                self.need("]")?;
                continue;
            }
            // On a line of its own a bracket starts something new.
            if self.peek() == "("
                && matches!(self.tokens[self.i - 1].1.as_str(), ")" | "]" | "}")
                && self.tokens[self.i - 1].0 == self.line()
            {
                // It stays there for `unclosed`.
                self.i += 1;
                let args = self.list(")")?;
                a = Expr::Apply(Box::new(a), "".into(), args);
                continue;
            }
            if min == 0 && self.take("|>") {
                a = self.pipe(a)?;
                continue;
            }
            let Some(prec) = binding(self.peek()) else {
                break;
            };
            if prec < min {
                break;
            }
            let op = self.pop();
            if op == "+" && self.peek() == "+" {
                return Err("expected a value after '+', found '+'".into());
            }
            let b = self.expr(prec + 1)?;
            a = match Operator::parse(&op) {
                Some(op) => Expr::Binary(op, Box::new(a), Box::new(b)),
                None => Expr::Call("matmul".into(), vec![a, b]),
            }
        }
        Ok(a)
    }
}

impl Expr {
    /// Whether it needs no variable and calls nothing.
    pub fn is_constant(&self) -> bool {
        match self {
            Self::Lit(_) => true,
            Self::Fn(_, taken) => taken.is_empty(),
            Self::Not(x) => x.is_constant(),
            Self::Binary(_, a, b) => a.is_constant() && b.is_constant(),
            Self::Array(all) => all.iter().all(Self::is_constant),
            Self::Dict(all) => all.iter().all(|(_, x)| x.is_constant()),
            _ => false,
        }
    }
    /// Whether working it out twice does no harm and takes no time.
    fn is_simple(&self) -> bool {
        match self {
            Self::Lit(_) | Self::Name(_) => true,
            Self::Binary(_, a, b) => {
                let small = |e: &Self| matches!(e, Self::Lit(_) | Self::Name(_));
                small(a) && small(b)
            }
            _ => false,
        }
    }
    /// The index and value when this is `set_at(target, index, value)`.
    pub fn set_at(&self, target: &str) -> Option<(&Expr, &Expr)> {
        match self {
            Self::Call(f, args) if f == "set_at" || f == SET_ITEM => match args.as_slice() {
                [Self::Name(n), i, x] if n == target => Some((i, x)),
                _ => None,
            },
            _ => None,
        }
    }
    pub fn update_of(&self, target: &str, ty: &str) -> Option<(&str, &[Expr])> {
        match self {
            Self::Call(op, args)
                if matches!(&**op, "put" | "push" | "set_at" | SET_ITEM)
                    && matches!(args.first(),Some(Self::Name(n)) if n==target) =>
            {
                Some((op, &args[1..]))
            }
            Self::Binary(Operator::Calc(Op::Add), left, right)
                if ty == "String" && matches!(&**left,Self::Name(n) if n==target) =>
            {
                Some(("+", std::slice::from_ref(right)))
            }
            _ => None,
        }
    }
}

impl Expr {
    pub fn csv_path(&self) -> R<Option<&Expr>> {
        if let Self::Call(n, args) = self
            && n == "csv_rows"
        {
            let [path] = args.as_slice() else {
                return Err("csv_rows expects one path".into());
            };
            return Ok(Some(path));
        }
        Ok(None)
    }
}

impl Parser {
    /// Lowered once, so every execution mode uses the same conversions and ordering.
    fn interpolate(&mut self, text: &str) -> R<Expr> {
        let literal = |s: String| Expr::Lit(Value::String(s.into()));
        let mut pieces = Vec::new();
        let mut chars = text.chars().peekable();
        let mut buf = String::new();
        while let Some(c) = chars.next() {
            match c {
                '{' | '}' if chars.next_if_eq(&c).is_some() => buf.push(c),
                '}' => return Err("unexpected '}' in formatted string".into()),
                '{' => {
                    if !buf.is_empty() {
                        pieces.push(literal(std::mem::take(&mut buf)));
                    }
                    let (mut inside, mut open, mut quoted) = (String::new(), 0, false);
                    loop {
                        let c = chars
                            .next()
                            .ok_or("unclosed placeholder in formatted string")?;
                        match c {
                            '"' => quoted = !quoted,
                            '{' if !quoted => open += 1,
                            '}' if !quoted && open == 0 => break,
                            '}' if !quoted => open -= 1,
                            _ => (),
                        }
                        inside.push(c)
                    }
                    pieces.push(Expr::Call("str".into(), vec![self.placeholder(&inside)?]));
                    if pieces.len() > 96 {
                        return Err("too many formatted string parts".into());
                    }
                }
                _ => buf.push(c),
            }
        }
        if !buf.is_empty() || pieces.is_empty() {
            pieces.push(literal(buf));
        }
        Ok(pieces
            .into_iter()
            .reduce(|a, b| Expr::Binary(Operator::Calc(Op::Add), Box::new(a), Box::new(b)))
            .unwrap())
    }
    /// What stands between { and } in a formatted string.
    fn placeholder(&mut self, text: &str) -> R<Expr> {
        if text.starts_with(name_start) && text.chars().all(name_part) {
            return Ok(self.named(text));
        }
        let wrong = || "invalid placeholder in formatted string".to_string();
        let tokens = lex(text).map_err(|_| wrong())?;
        // One line, so that the place of a mistake stays the one of the text.
        if tokens.len() < 2 || text.contains(['\n', '#']) {
            return Err(wrong());
        }
        let tokens = tokens.into_iter().map(|t| (self.line(), t.1)).collect();
        let outer = (std::mem::replace(&mut self.tokens, tokens), self.i);
        self.i = 0;
        let x = self.expr(0);
        let done = self.peek().is_empty();
        (self.tokens, self.i) = outer;
        match x {
            Ok(x) if done => Ok(x),
            _ => Err(wrong()),
        }
    }
}

#[derive(Debug)]
pub struct ModuleSource {
    pub name: String,
    pub text: String,
}
impl Function {
    pub fn annotate(&self, error: String) -> String {
        // A stand-in for a function in another process, which said where the mistake is.
        if self.3.as_ref().is_some_and(|src| src.name.is_empty()) {
            let rest = error.strip_prefix("line ").and_then(|x| x.split_once(": "));
            return rest.map_or(error.clone(), |x| x.1.to_owned());
        }
        // A mistake that already has its place in a module: the line of this call is in a module
        // too, and the main file is named next.
        if self.3.is_some() && error.contains("\n  ") {
            let rest = error.strip_prefix("line ").and_then(|x| x.split_once(": "));
            if let Some((_, rest)) = rest.filter(|x| x.0.bytes().all(|b| b.is_ascii_digit())) {
                return rest.to_owned();
            }
        }
        if let Some(src) = &self.3
            && !error.contains("\n  ")
            && error.contains("line ")
        {
            return format!("{}: {}", src.name, editor::render(&src.text, error));
        }
        error
    }
}
pub fn module_block(name: String, src: &str) -> R<Block> {
    module_block_of(name, src, parse)
}
/// The same with something else that reads it.
pub fn module_block_of(name: String, src: &str, read: impl FnOnce(&str) -> R<Block>) -> R<Block> {
    let mut block = read(src).map_err(|e| format!("{name}: {}", editor::render(src, e)))?;
    if !block.iter().any(|(_, stmt)| matches!(stmt, Stmt::Def(..))) {
        return Ok(block);
    }
    let source = Rc::new(ModuleSource {
        name,
        text: src.to_owned(),
    });
    for (_, stmt) in &mut block {
        if let Stmt::Def(_, f) = stmt {
            f.3 = Some(source.clone());
        }
    }
    Ok(block)
}
