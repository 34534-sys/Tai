use super::*;
use crate::ir::{Op, Test};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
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
    fn parse(text: &str) -> Option<Self> {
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
    fn new() -> Self {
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
/// Some editors on Windows put this invisible mark at the start of a file.
pub fn unmarked(src: &str) -> &str {
    src.strip_prefix('\u{feff}').unwrap_or(src)
}
pub fn lex(src: &str) -> R<Vec<(usize, String)>> {
    let mut tokens = vec![];
    let mut last_line = 1;
    for (n, line) in unmarked(src).lines().enumerate() {
        last_line = n + 1;
        let mut it = line.chars().peekable();
        while let Some(c) = it.next() {
            if c.is_whitespace() {
                continue;
            }
            if c == '#' || (c == '/' && it.peek() == Some(&'/')) {
                break;
            }
            let mut s = c.to_string();
            if name_start(c) {
                while let Some(x) = it.next_if(|x| name_part(*x)) {
                    s.push(x)
                }
            } else if c.is_ascii_digit() {
                while let Some(x) = it.next_if(char::is_ascii_digit) {
                    s.push(x)
                }
                if it.peek() == Some(&'.') && it.clone().nth(1).is_some_and(|x| x.is_ascii_digit())
                {
                    s.push(it.next().unwrap());
                    while let Some(x) = it.next_if(char::is_ascii_digit) {
                        s.push(x)
                    }
                }
                if let Some(x) = it.next_if(|c| matches!(c, 'e' | 'E')) {
                    s.push(x);
                    if let Some(x) = it.next_if(|c| matches!(c, '+' | '-')) {
                        s.push(x)
                    }
                    while let Some(x) = it.next_if(char::is_ascii_digit) {
                        s.push(x)
                    }
                }
            } else if c == '"' {
                loop {
                    match it.next() {
                        Some('"') => break,
                        Some('\\') => s.push(match it.next() {
                            Some('n') => '\n',
                            Some('r') => '\r',
                            Some('t') => '\t',
                            Some(x @ ('"' | '\\')) => x,
                            _ => return Err(format!("line {}: invalid escape", n + 1)),
                        }),
                        Some(x) => s.push(x),
                        None => return Err(format!("line {}: unclosed string", n + 1)),
                    }
                }
            } else if let Some(x) = it.next_if(|x| {
                matches!(
                    (c, *x),
                    ('+' | '-' | '*' | '/' | '<' | '>' | '=' | '!', '=')
                        | ('-', '>')
                        | ('.', '.')
                        | ('&', '&')
                        | ('|', '|' | '>')
                )
            }) {
                s.push(x)
            }
            tokens.push((n + 1, s))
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
    parse_after(src, HashSet::new())
}
/// The same for a program that goes on after others, which made some variables.
pub fn parse_after(src: &str, known: HashSet<Rc<str>>) -> R<Block> {
    let tokens = lex(src)?;
    let mut p = Parser {
        tokens,
        i: 0,
        depth: 0,
        loops: 0,
        scopes: vec![known],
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
    fn ty(&mut self) -> R<String> {
        let mut ty = self.name()?;
        if matches!(ty.as_str(), "Array" | "Dict") && self.take("<") {
            let elem = self.name()?;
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
        self.scopes.push(HashSet::new());
        let result = self.block(true);
        self.scopes.pop();
        self.depth -= 1;
        result
    }
    fn looped(&mut self, item: Option<&Rc<str>>) -> R<Block> {
        self.loops += 1;
        self.scopes.push(item.into_iter().cloned().collect());
        let result = self.body();
        self.scopes.pop();
        self.loops -= 1;
        result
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
            } else if self.take("fn") {
                if nested {
                    return Err("functions must be top level".into());
                }
                let name = self.name()?;
                self.need("(")?;
                let mut args = vec![];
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
                    args.push((a, ty));
                    if !self.take(",") {
                        self.need(")")?;
                        break;
                    }
                }
                let ty = if self.take("->") {
                    self.ty()?
                } else {
                    String::new()
                };
                // Only its parameters: a function does not see the variables outside.
                let own = args.iter().map(|(a, _)| a.clone()).collect();
                let outer = std::mem::replace(&mut self.scopes, vec![own]);
                let body = if self.take("=") {
                    vec![(self.line(), Stmt::Return(self.expr(0)?))]
                } else {
                    self.body()?
                };
                self.scopes = outer;
                Stmt::Def(name, Function(args, ty, body, None))
            } else if self.take("if") {
                self.conditional()?
            } else if self.take("while") {
                Stmt::While(Loop::new(), self.expr(0)?, self.looped(None)?)
            } else if self.take("for") {
                let name = shared(&self.name()?);
                self.need("in")?;
                let a = self.expr(0)?;
                if self.take("..") {
                    let (end, body) = (self.expr(0)?, self.looped(Some(&name))?);
                    Stmt::For(Loop::new(), name, a, end, body)
                } else {
                    let body = self.looped(Some(&name))?;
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
            return self.list(")");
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
            if raw.contains(['.', 'e', 'E']) {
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
            let n = self.name()?;
            if self.take("(") {
                let args = self.arguments(&n, 0)?;
                Expr::Call(n.as_str().into(), args)
            } else {
                Expr::Name(n.as_str().into())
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
            return Ok(Expr::Name(text.into()));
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
    let mut block = parse(src).map_err(|e| format!("{name}: {}", editor::render(src, e)))?;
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
