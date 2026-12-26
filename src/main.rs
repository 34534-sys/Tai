#[macro_use]
mod packed;
mod allow;
mod arguments;
mod autograd;
mod bits;
mod bounds;
mod bytes;
mod cells;
mod chart;
mod check;
mod code;
mod columns;
mod compare;
mod curves;
mod data;
mod editor;
mod embed;
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
mod emit;
mod fast;
mod fmt;
mod formula;
mod frame;
mod front;
#[cfg(test)]
mod fuzz;
mod groups;
mod higher;
mod hot;
mod html;
mod ir;
mod jit;
mod layers;
mod lists;
mod lsp;
mod math;
mod measure;
mod metal;
mod modules;
mod moves;
mod names;
mod nn;
mod notebook;
mod onnx;
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
mod own;
mod parallel;
mod pictures;
#[cfg(target_arch = "wasm32")]
mod playground;
mod pool;
mod rust;
mod sandbox;
mod secret;
mod separate;
#[cfg(not(target_arch = "wasm32"))]
mod sign;
mod small;
mod speak;
mod sqlite;
mod stack;
mod support;
mod tensor;
mod ui;
mod uses;
mod web;
include!("letters.rs");
include!("values.rs");
include!("fields.rs");
include!("structs.rs");
include!("output.rs");
mod compiler;
mod files;
mod parser;
mod process;
mod project;
mod quick;
mod stats;
mod text;
mod thai;
#[cfg(not(test))]
#[global_allocator]
static MEMORY: pool::Pool = pool::Pool;
// Counts what is in memory.
#[cfg(test)]
#[global_allocator]
static MEMORY: hot::tests::memory::Counting = hot::tests::memory::Counting;
use jit::Fast;
use parser::*;
use std::{
    collections::HashMap,
    io::{self, Write},
    rc::Rc,
};
/// The value of a variable, whether it can change, and the type its elements must have.
type Binding = (Value, bool, Option<Rc<str>>);
/// A struct type as the program declares it.
struct Schema {
    shape: &'static Shape,
    fields: Vec<(Rc<str>, String)>,
    /// Where the value of each field is in a struct.
    places: Vec<usize>,
}
impl Schema {
    fn new(name: &str, fields: &[(Rc<str>, String)]) -> Self {
        let mut names: Vec<_> = fields.iter().map(|f| &*f.0).collect();
        if parser::case_of(name).is_none() {
            names.sort_unstable()
        }
        let shape = Shape::find(name, &names);
        let place = |f: &(Rc<str>, String)| shape.place(&f.0).expect("the name is there");
        Self {
            shape,
            places: fields.iter().map(place).collect(),
            fields: fields.to_vec(),
        }
    }
}
impl Shape {
    /// The one with these names. Programs have few, so none of them is ever given up.
    fn find(name: &str, fields: &[&str]) -> &'static Self {
        static ALL: std::sync::Mutex<Vec<&Shape>> = std::sync::Mutex::new(vec![]);
        let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(known) = all.iter().find(|s| s.name == name && s.fields == fields) {
            return known;
        }
        let kept = |s: &str| &*Box::leak(Box::<str>::from(s));
        let fields: Vec<_> = fields.iter().map(|f| kept(f)).collect();
        let new = Box::leak(Box::new(Self {
            name: kept(name),
            kind: kept(parser::case_of(name).map_or(name, |x| x.0)),
            fields: Vec::leak(fields),
        }));
        all.push(new);
        new
    }
}
#[derive(Default)]
struct Vm {
    workers: usize,
    args: Vec<String>,
    structs: HashMap<String, Rc<Schema>>,
    pure: HashMap<String, Rc<fast::Pure>>,
    jit: std::cell::RefCell<jit::Jit>,
    functions: HashMap<String, Rc<Function>>,
    // What each called name turned out to be. Cleared when a name is defined.
    callees: Vec<(Rc<str>, Callee)>,
    // The variables of all running functions. Scopes follow the text of the program, so a
    // use of a name always finds its variable at the same distance from `base`.
    stack: Vec<(Rc<str>, Binding)>,
    /// Where the running function starts.
    base: usize,
    /// Where the innermost block starts.
    scope: usize,
    depth: usize,
    /// Whether the person at the keyboard has read what happens to fractions.
    told: bool,
    /// Whether the program ends with its first error, so that nobody looks at the variables
    /// after that.
    ends: bool,
    // Inside attempt(...), a program reads the reason, so no place is added to it.
    attempts: usize,
    rng: u64,
    start: Option<std::time::Instant>,
    end: stack::End,
}
// Finding what a name means takes many comparisons, so calls do it once per name.
#[derive(Clone)]
enum Callee {
    Function(Rc<hot::Own>),
    /// Only works with numbers.
    Pure(Rc<fast::Pure>, Rc<hot::Own>),
    Struct(Rc<Schema>),
    /// Needs nothing but its arguments.
    Direct(Direct),
    Data,
    Math,
    /// Needs its arguments unevaluated, or their number or types, to be told apart.
    Other,
}
/// A built-in function that needs nothing but its arguments.
fn direct(n: &str) -> Option<Direct> {
    let data = data::direct(n).or_else(|| text::direct(n));
    data.or_else(|| lists::direct(n)).or_else(|| basic(n))
}
/// How code that calls a built-in function again and again gets there. Looking for the name
/// each time would often take longer than the work.
#[derive(Clone, Copy)]
enum Way {
    Direct(Direct),
    /// The same for numbers and arrays. `Vm::builtin` takes everything else.
    Plain(math::Plain),
    /// In a module that needs nothing but the arguments.
    Module(fn(&str, &[Value]) -> R<Value>),
    Table,
    /// `Vm::apply` finds it.
    Unknown,
}
impl Way {
    /// For a name that the program gives no meaning of its own.
    fn to(n: &str) -> Self {
        if let Some(f) = direct(n) {
            Self::Direct(f)
        } else if let Some(f) = math::plain(n) {
            Self::Plain(f)
        } else if sqlite::signature(n).is_some() {
            Self::Module(sqlite::call)
        } else if html::known(n) {
            Self::Module(html::call)
        } else if frame::signature(n).is_some() {
            Self::Table
        } else if stats::signature(n).is_some() && n != "predict" {
            Self::Module(stats::call)
        } else {
            Self::Unknown
        }
    }
}
// Only fuse simple variable reads. Expressions with side effects use ordinary evaluation.
fn column_read(args: &[Expr]) -> Option<(&str, &str)> {
    use Expr::*;
    let (object, key): (&Expr, &str) = match args {
        [Field(base, key)] => (base, key),
        [Index(base, key)] => match key.as_ref() {
            Lit(Value::String(k)) => (base, k),
            _ => return None,
        },
        _ => return None,
    };
    if let Name(n) = object {
        Some((n, key))
    } else {
        None
    }
}
// Keep the innermost line when an error passes through several blocks.
fn at_line(line: &usize, e: String) -> String {
    if e.starts_with("line ") {
        e
    } else {
        format!("line {line}: {e}")
    }
}
// How a statement ends. Loops absorb Break and Continue, calls absorb Return.
enum Flow {
    Next,
    Return(Value),
    Break,
    Continue,
}
fn unknown(n: &str) -> String {
    format!("unknown variable '{n}'")
}
impl Vm {
    /// Where the variable is that this use of a name means.
    #[inline(always)]
    fn find(&self, n: &Word) -> Option<usize> {
        let at = self.base + n.at.get();
        if let Some((name, _)) = self.stack.get(at)
            && Rc::ptr_eq(name, &n.name)
        {
            debug_assert_eq!(self.search(n), Some(at), "{n:?}");
            return Some(at);
        }
        self.locate(n)
    }
    #[inline(never)]
    fn locate(&self, n: &Word) -> Option<usize> {
        let at = self.search(n)?;
        n.at.set(at - self.base);
        Some(at)
    }
    fn search(&self, n: &str) -> Option<usize> {
        let mut own = self.stack[self.base..].iter();
        Some(self.base + own.rposition(|(name, _)| **name == *n)?)
    }
    pub(crate) fn read(&self, n: &str) -> Option<&Binding> {
        Some(&self.stack[self.search(n)?].1)
    }
    fn lookup(&mut self, n: &str) -> R<&mut Binding> {
        match self.search(n) {
            Some(at) => Ok(&mut self.stack[at].1),
            None => Err(unknown(n)),
        }
    }
    fn boolean(&mut self, e: &Expr) -> R<bool> {
        match self.eval(e)? {
            Value::Bool(x) => Ok(x),
            x => Err(x.unexpected("Bool")),
        }
    }
    fn eval(&mut self, e: &Expr) -> R<Value> {
        use Expr::*;
        match e {
            Lit(v) => Ok(v.clone()),
            Name(n) => match self.find(n) {
                Some(at) => Ok(self.stack[at].1.0.clone()),
                None => Err(unknown(n)),
            },
            Binary(op, a, b) => match op {
                Operator::Calc(op) => {
                    let (a, b) = (self.eval(a)?, self.eval(b)?);
                    op.on(a, b)
                }
                Operator::Test(test) => {
                    let (a, b) = (self.eval(a)?, self.eval(b)?);
                    test.on(a, b)
                }
                Operator::And => Ok(Value::Bool(self.boolean(a)? && self.boolean(b)?)),
                Operator::Or => Ok(Value::Bool(self.boolean(a)? || self.boolean(b)?)),
            },
            Call(n, args) => self.call(n, args),
            // Reading part of a variable does not copy the whole.
            Field(a, k) => match &**a {
                Name(n) => match self.find(n) {
                    Some(at) => field(&self.stack[at].1.0, k),
                    None => Err(unknown(n)),
                },
                _ => field(&self.eval(a)?, k),
            },
            Index(a, i) => match &**a {
                Name(n) => {
                    let at = self.find(n).ok_or_else(|| unknown(n))?;
                    let key = self.eval(i)?;
                    index(&self.stack[at].1.0, &key)
                }
                _ => {
                    let a = self.eval(a)?;
                    index(&a, &self.eval(i)?)
                }
            },
            Fn(n, taken) => {
                // The parser only knows the text around this.
                if let Some(at) = self.find(n) {
                    return Ok(self.stack[at].1.0.clone());
                }
                let taken = self.values(taken)?;
                self.function_value(&n.name, taken)
            }
            Apply(f, n, args) => {
                let f = self.eval(f)?;
                if !n.is_empty() && !matches!(f, Value::Function(_)) {
                    return self.call(n, args);
                }
                let args = self.values(args)?;
                self.call_value(&f, "", args)
            }
            Named(k, _) => Err(format!("'{k}' has no place here")),
            Not(a) => Ok(Value::Bool(!self.boolean(a)?)),
            Array(items) => Ok(Value::Array(Rc::new(self.values(items)?.into()))),
            Dict(items) => self.dict(items),
        }
    }
    #[inline(never)]
    fn dict(&mut self, items: &[(Rc<str>, Expr)]) -> R<Value> {
        let mut fields = Fields::with_room(items.len());
        for (k, e) in items {
            if fields.insert(k.clone(), self.eval(e)?).is_some() {
                return Err(format!("duplicate key {k}"));
            }
        }
        Ok(dict(fields))
    }
    #[inline(always)]
    fn callee(&mut self, n: &Rc<str>, place: &std::cell::Cell<usize>) -> Callee {
        if let Some((name, known)) = self.callees.get(place.get())
            && Rc::ptr_eq(name, n)
        {
            return known.clone();
        }
        self.resolve(n, place)
    }
    #[inline(never)]
    fn resolve(&mut self, n: &Rc<str>, place: &std::cell::Cell<usize>) -> Callee {
        let at = self.callees.iter().position(|(name, _)| **name == **n);
        let at = at.unwrap_or_else(|| {
            self.callees.push((n.clone(), self.meaning(n)));
            self.callees.len() - 1
        });
        place.set(at);
        self.callees[at].1.clone()
    }
    fn meaning(&self, n: &str) -> Callee {
        // The same order as in `call_other`.
        if matches!(
            n,
            "window"
                | "window_test"
                | "serve"
                | "serve_n"
                | "parallel_map"
                | "attempt"
                | "sum"
                | "csv_rows"
        ) || sqlite::signature(n).is_some()
            || html::known(n)
        {
            Callee::Other
        } else if let Some(schema) = self.structs.get(n) {
            Callee::Struct(schema.clone())
        } else if data::signature(n).is_some() {
            data::direct(n).map_or(Callee::Data, Callee::Direct)
        } else if let Some(f) = self.functions.get(n) {
            let own = Rc::new(hot::Own::new(n, f, self.jit.borrow().any_limit()));
            match self.pure.get(n) {
                Some(pure) => Callee::Pure(pure.clone(), own),
                None => Callee::Function(own),
            }
        } else if frame::signature(n).is_some()
            || (0..=4).any(|argc| nn::signature(n, argc).is_some())
            || stats::signature(n).is_some()
        {
            Callee::Other
        } else if let Some(f) = text::direct(n)
            .or_else(|| lists::direct(n))
            .or_else(|| bits::direct(n))
            .or_else(|| chart::direct(n))
            .or_else(|| secret::direct(n))
            .or_else(|| separate::direct(n))
            .or_else(|| pictures::direct(n))
        {
            Callee::Direct(f)
        } else if files::signature(n).is_some()
            || process::signature(n).is_some()
            || metal::FUNCTIONS.contains(&n)
        {
            Callee::Other
        } else if math::BUILTINS.contains(&n) || math::TRAINING.contains(&n) {
            Callee::Math
        } else {
            basic(n).map_or(Callee::Other, Callee::Direct)
        }
    }
    fn call(&mut self, n: &Word, args: &[Expr]) -> R<Value> {
        let callee = self.callee(&n.name, &n.at);
        match &callee {
            Callee::Function(own) if own.f.0.len() == args.len() => match args {
                [a] => {
                    let v = [self.eval(a)?];
                    self.call_own(own, v)
                }
                [a, b] => {
                    let v = [self.eval(a)?, self.eval(b)?];
                    self.call_own(own, v)
                }
                _ => {
                    let v = self.values(args)?;
                    self.call_own(own, v)
                }
            },
            Callee::Pure(pure, own) if own.f.0.len() == args.len() => match args {
                [a] => {
                    let v = [self.eval(a)?];
                    self.call_pure(pure, own, v)
                }
                [a, b] => {
                    let v = [self.eval(a)?, self.eval(b)?];
                    self.call_pure(pure, own, v)
                }
                _ => {
                    let v = self.values(args)?;
                    self.call_pure(pure, own, v)
                }
            },
            Callee::Struct(schema) => self.create(schema, args),
            Callee::Function(_) | Callee::Pure(..) | Callee::Other => self.call_other(n, args),
            // Most calls have few arguments, which need no allocation.
            _ => match args {
                [a] => {
                    let v = [self.eval(a)?];
                    self.call_simple(&callee, n, &v)
                }
                [a, b] => {
                    let v = [self.eval(a)?, self.eval(b)?];
                    self.call_simple(&callee, n, &v)
                }
                _ => {
                    let v = self.values(args)?;
                    self.call_simple(&callee, n, &v)
                }
            },
        }
    }
    fn call_pure<V>(&mut self, pure: &fast::Pure, own: &hot::Own, v: V) -> R<Value>
    where
        V: AsRef<[Value]> + AsMut<[Value]> + IntoIterator<Item = Value>,
    {
        match self.compiled(pure, &own.f, v.as_ref()) {
            Some(x) => Ok(x),
            // Code for numbers is the fastest, so it is worth waiting for.
            None if pure.hopeful() => self.enter(&own.f, v),
            None => self.call_own(own, v),
        }
    }
    /// A function of the program, with arguments that are there already.
    pub fn call_values(&mut self, n: &Word, v: &[Value]) -> R<Value> {
        match self.callee(&n.name, &n.at) {
            Callee::Function(own) => self.call_own(&own, v.to_vec()),
            Callee::Pure(pure, own) => self.call_pure(&pure, &own, v.to_vec()),
            _ => match (n.strip_prefix(higher::CALL), v) {
                (Some(n), [f, args @ ..]) => self.call_value(f, n, args.to_vec()),
                _ if n == higher::MAKE
                    && let [Value::String(name), taken @ ..] = v =>
                {
                    self.function_value(&shared(name), taken.to_vec())
                }
                _ => self.apply(n, v),
            },
        }
    }
    /// The same for a built-in function.
    pub fn apply(&mut self, n: &Word, v: &[Value]) -> R<Value> {
        match self.callee(&n.name, &n.at) {
            Callee::Other => self.other(n, v),
            callee => self.call_simple(&callee, n, v),
        }
    }
    fn go(&mut self, way: Way, n: &Word, v: &[Value]) -> R<Value> {
        match way {
            Way::Direct(f) => f(v),
            Way::Plain(f) => f(v).unwrap_or_else(|| self.builtin(n, v)),
            Way::Module(f) => f(n, v),
            Way::Table => frame::call(n, v, self.workers),
            Way::Unknown => self.apply(n, v),
        }
    }
    fn call_simple(&mut self, callee: &Callee, n: &str, v: &[Value]) -> R<Value> {
        match callee {
            Callee::Direct(f) => f(v),
            Callee::Data => data::call(n, v, &self.args),
            _ => self.builtin(n, v),
        }
    }
    #[inline(never)]
    fn create(&mut self, schema: &Schema, args: &[Expr]) -> R<Value> {
        if args.len() != schema.fields.len() {
            self.values(args)?;
            let name = called(schema.shape.name);
            return Err(format!("{name} expects {} fields", schema.fields.len()));
        }
        let mut new = Struct::new(schema.shape, []);
        for (&place, e) in schema.places.iter().zip(args) {
            let x = self.eval(e)?;
            new.values_mut()[place] = x
        }
        for (&place, (_, t)) in schema.places.iter().zip(&schema.fields) {
            new.values()[place].check(t)?
        }
        Ok(Value::Struct(new))
    }
    /// The same with values that are there already.
    fn create_of(&mut self, schema: &Schema, v: Vec<Value>) -> R<Value> {
        let all: Vec<_> = v.into_iter().map(Expr::Lit).collect();
        self.create(schema, &all)
    }
    fn enter(&mut self, f: &Function, args: impl IntoIterator<Item = Value>) -> R<Value> {
        if self.depth >= stack::DEEPEST || self.end.near() {
            return Err("call depth exceeded".into());
        }
        notebook::look()?;
        let start = self.stack.len();
        let mut fits = Ok(());
        for ((k, t), x) in f.0.iter().zip(args) {
            if fits.is_ok() {
                fits = x.check(t)
            }
            self.stack.push((k.clone(), (x, false, None)));
        }
        if let Err(e) = fits {
            self.stack.truncate(start);
            return Err(e);
        }
        let outer = std::mem::replace(&mut self.base, start);
        self.depth += 1;
        let result = self.nested(&f.2, start);
        self.depth -= 1;
        self.base = outer;
        let x = match result.map_err(|e| self.placed(e, |e| f.annotate(e)))? {
            Flow::Return(x) => x,
            _ => Value::Unit,
        };
        x.check(&f.1)?;
        Ok(x)
    }
    /// The function that a window or a server calls takes one Dict and gives one. Without types
    /// this shows when it runs.
    fn handler(&self, key: &str, what: &str, input: &str) -> R<()> {
        let f = self
            .functions
            .get(key)
            .ok_or_else(|| format!("unknown function '{key}'"))?;
        let fine = |t: &str| matches!(t, "Dict" | "");
        if f.0.len() != 1 || !fine(&f.0[0].1) || !fine(&f.1) {
            return Err(format!(
                "{what} handler must be fn {key}({input}: Dict) -> Dict"
            ));
        }
        Ok(())
    }
    #[inline(never)]
    fn call_other(&mut self, n: &str, args: &[Expr]) -> R<Value> {
        if matches!(n, "window" | "window_test") {
            let (config, script, key) = window_args(n, args)?;
            self.handler(key, "window", "event")?;
            let config = self.eval(config)?;
            let script = script.map(|v| self.eval(v)).transpose()?;
            return ui::run(config, script, |event| {
                self.eval(&Expr::Call(key.into(), vec![Expr::Lit(event)]))
            });
        }
        if matches!(n, "serve" | "serve_n") {
            let (port, count, key) = server_args(n, args)?;
            self.handler(key, "HTTP", "req")?;
            let port = self.eval(port)?.int()?;
            let count = count.map(|e| self.eval(e)?.int()).transpose()?;
            return web::serve(port, count, |req| {
                self.eval(&Expr::Call(key.into(), vec![Expr::Lit(req)]))
            });
        }
        if n == "parallel_map" {
            let [a, b, Expr::Name(key)] = args else {
                return Err("expected parallel_map(start, end, function)".into());
            };
            let plan = self
                .functions
                .get(&**key)
                .and_then(|f| ir::Plan::mapper(f))
                .ok_or("parallel_map requires a pure arithmetic Int -> Int function")?;
            let start = self.eval(a)?.int()?;
            let end = self.eval(b)?.int()?;
            return plan.map(start, end, self.workers);
        }
        if n == "attempt" {
            let [e] = args else {
                return Err("attempt expects one expression".into());
            };
            self.attempts += 1;
            let result = self.eval(e);
            self.attempts -= 1;
            return Ok(data::result(result));
        }
        if matches!(n, "sum" | "mean")
            && !self.functions.contains_key(n)
            && !self.structs.contains_key(n)
            && let Some((base, key)) = column_read(args)
            && let Value::Frame(df) = &self.lookup(base)?.0
        {
            return column_of(n, df, key);
        }
        let v = self.values(args)?;
        self.other(n, &v)
    }
    /// A function that `meaning` could not tell apart, with its arguments.
    fn other(&mut self, n: &str, v: &[Value]) -> R<Value> {
        if sqlite::signature(n).is_some() {
            return sqlite::call(n, v);
        }
        if html::known(n) {
            return html::call(n, v);
        }
        if n == "csv_rows" || data::signature(n).is_some() {
            return data::call(n, v, &self.args);
        }
        if !self.functions.contains_key(n) {
            if let Some(done) = self.higher(n, v) {
                return done;
            }
            if frame::signature(n).is_some() {
                return frame::call(n, v, self.workers);
            }
            if nn::signature(n, v.len()).is_some()
                || (n == "predict" && matches!(v.first(), Some(Value::Model(_))))
            {
                return nn::call(n, v, self);
            }
            if stats::signature(n).is_some() {
                return stats::call(n, v);
            }
            if text::signature(n).is_some() {
                return text::call(n, v);
            }
            if let Some(f) = lists::direct(n) {
                return f(v);
            }
            if files::signature(n).is_some() {
                return files::call(n, v);
            }
            if process::signature(n).is_some() {
                return process::call(n, v);
            }
            return self.standard(n, v);
        }

        // `call` handles calls with the right number of arguments.
        let expected = self.functions.get(n).map_or(0, |f| f.0.len());
        Err(format!("{n} expects {expected} arguments"))
    }
    fn values(&mut self, v: &[Expr]) -> R<Vec<Value>> {
        v.iter().map(|e| self.eval(e)).collect()
    }
    /// Runs a block whose variables start at `start`, which may include some already there.
    fn nested(&mut self, b: &Block, start: usize) -> R<Flow> {
        let outer = std::mem::replace(&mut self.scope, start);
        let r = self.run(b, false);
        self.scope = outer;
        self.stack.truncate(start);
        r
    }
    #[cold]
    fn placed(&self, e: String, place: impl Fn(String) -> String) -> String {
        if self.attempts == 0 { place(e) } else { e }
    }
    fn run(&mut self, b: &Block, echo: bool) -> R<Flow> {
        for (line, s) in b {
            let flow = self
                .step(s, echo)
                .map_err(|e| self.placed(e, |e| at_line(line, e)))?;
            if !matches!(flow, Flow::Next) {
                return Ok(flow);
            }
        }
        Ok(Flow::Next)
    }
    // Definitions come first, so a function may use one written further down.
    fn program(&mut self, b: &Block, echo: bool) -> R<()> {
        for definitions in [true, false] {
            for (line, s) in b {
                if matches!(s, Stmt::Def(..) | Stmt::Struct(..)) == definitions {
                    self.step(s, echo)
                        .map_err(|e| self.placed(e, |e| at_line(line, e)))?;
                }
            }
        }
        Ok(())
    }
    fn step(&mut self, s: &Stmt, echo: bool) -> R<Flow> {
        use Stmt::*;
        match s {
            Import(_) => return Err("import requires a file".into()),
            Struct(n, fields) => {
                if check::reserved(n) {
                    return Err(check::built_in(n));
                }
                if check::built_in_type(n) {
                    return Err(format!("'{n}' is a built-in type, choose another name"));
                }
                if self.functions.contains_key(n) || self.structs.contains_key(n) {
                    return Err(format!("duplicate struct '{n}'"));
                }
                self.structs
                    .insert(n.clone(), Rc::new(Schema::new(n, fields)));
                self.forget()
            }
            Def(n, f) => {
                if check::reserved(n) {
                    return Err(check::built_in(n));
                }
                if self.structs.contains_key(n) || self.functions.contains_key(n) {
                    return Err(format!("duplicate function '{n}'"));
                }
                // Such code looks for nobody who wants to stop it, and knows other functions.
                if let Some(pure) = fast::Pure::new(n, f).filter(|_| !notebook::on()) {
                    self.pure.insert(n.clone(), Rc::new(pure));
                }
                self.functions.insert(n.clone(), Rc::new(f.clone()));
                self.forget()
            }
            Bind(n, m, t, e) => {
                // Without `var` or a type this changes a variable that is already there.
                let set = !m && t.is_empty() && n.at.get() != Word::NEW && !n.is_own();
                if set && self.update_binding(n, e)? {
                    return Ok(Flow::Next);
                }
                let v = self.eval(e)?;
                v.check(t)?;
                if set && self.find(n).is_some() {
                    self.assign(n, v)?
                } else {
                    self.bind(n, *m, t, e, v)?
                }
            }
            Set(n, e) => {
                if self.update_binding(n, e)? {
                    return Ok(Flow::Next);
                }
                let v = self.eval(e)?;
                self.assign(n, v)?
            }
            Return(e) => {
                if self.depth == 0 {
                    return Err("return outside function".into());
                }
                return Ok(Flow::Return(self.eval(e)?));
            }
            Break => return Ok(Flow::Break),
            Continue => return Ok(Flow::Continue),
            Eval(e) => {
                let x = self.eval(e)?;
                if echo && x != Value::Unit {
                    all_printed()?;
                    if notebook::on() {
                        notebook::show(&x)?
                    } else {
                        println!("{}", x.show())
                    }
                    if let Some(note) = check::lost_fraction(e).filter(|_| !self.told) {
                        self.told = matches!(x, Value::Int(_));
                        if self.told && notebook::on() {
                            notebook::note(&note)
                        } else if self.told {
                            eprintln!("note: {note}")
                        }
                    }
                }
            }
            If(c, a, b) => {
                let b = if self.boolean(c)? { a } else { b };
                if !b.is_empty() {
                    return self.nested(b, self.stack.len());
                }
            }
            While(id, c, b) => {
                // Counts on from earlier runs of the same loop.
                let mut wait = self.jit.borrow().wait(*id);
                let (mut rounds, mut copies) = (0, hot::Copies::new());
                loop {
                    let much = copies.much();
                    if rounds == wait || much > 0 {
                        self.jit.borrow_mut().copied(*id, much, b);
                        match self.fast_while(*id, c, b, rounds) {
                            Fast::Done => return Ok(Flow::Next),
                            Fast::Answer(x) => return Ok(Flow::Return(x)),
                            Fast::Failed(e) => return Err(e),
                            Fast::From(more) => (rounds, wait) = (0, more),
                        }
                    }
                    notebook::look()?;
                    if !self.boolean(c)? {
                        break;
                    }
                    match self.nested(b, self.stack.len())? {
                        Flow::Next | Flow::Continue => {}
                        Flow::Break => break,
                        done => return Ok(done),
                    }
                    rounds += 1;
                }
                self.jit.borrow_mut().note(*id, rounds)
            }
            Each(id, n, source, b) => {
                if let Some(path) = source.csv_path()? {
                    let rows = data::rows(self.eval(path)?)?;
                    return self.each_row(*id, n, rows, b);
                } else {
                    let xs = match self.eval(source)? {
                        Value::Array(xs) => xs,
                        x => return Err(x.unexpected("Array")),
                    };
                    return self.rounds(*id, n, 0..xs.len() as i64, Some(&xs), b);
                }
            }
            For(id, n, a, z, b) => {
                let range = self.eval(a)?.int()?..self.eval(z)?.int()?;
                return self.rounds(*id, n, range, None, b);
            }
        }
        Ok(Flow::Next)
    }
    /// The rounds of a `for` loop, for numbers or the values of an array.
    #[inline(never)]
    fn rounds(
        &mut self,
        id: Loop,
        n: &Rc<str>,
        mut left: std::ops::Range<i64>,
        source: Option<&Rc<Buffer>>,
        b: &Block,
    ) -> R<Flow> {
        let mut copies = hot::Copies::new();
        let mut fast = self.fast_loop(id, n, left.clone(), source, b);
        loop {
            match fast {
                Fast::Done => return Ok(Flow::Next),
                Fast::Answer(x) => return Ok(Flow::Return(x)),
                Fast::Failed(e) => return Err(e),
                Fast::From(i) => left.start = i,
            }
            let much = loop {
                let Some(i) = left.next() else {
                    return Ok(Flow::Next);
                };
                let x = match source {
                    Some(xs) => xs.get(i as usize).unwrap(),
                    None => Value::Int(i),
                };
                match self.round(n, x, b)? {
                    Flow::Next | Flow::Continue => {}
                    Flow::Break => return Ok(Flow::Next),
                    done => return Ok(done),
                }
                let much = copies.much();
                if much > 0 {
                    break much;
                }
            };
            self.jit.borrow_mut().copied(id, much, b);
            fast = self.hot_loop(id, n, left.clone(), source, b)
        }
    }
    /// Runs the body of a loop with a value for its variable.
    #[inline(always)]
    fn round(&mut self, n: &Rc<str>, x: Value, b: &Block) -> R<Flow> {
        notebook::look()?;
        let start = self.stack.len();
        self.stack.push((n.clone(), (x, false, None)));
        self.nested(b, start)
    }
    /// Makes a variable in the innermost block.
    fn bind(&mut self, n: &Word, mutable: bool, t: &str, e: &Expr, v: Value) -> R<()> {
        let guard = if t.is_empty() && matches!(v, Value::Array(_) | Value::Dict(_)) {
            match e {
                Expr::Name(key) => self.read(key).and_then(|binding| binding.2.clone()),
                Expr::Call(key, _) if key == "parallel_map" => Some(Rc::from("Array<Int>")),
                Expr::Call(key, _) => data::signature(key)
                    .map(|s| s.1)
                    .or_else(|| self.functions.get(&**key).map(|f| f.1.as_str()))
                    .filter(|ty| ty.contains('<'))
                    .map(Rc::from),
                _ => None,
            }
        } else {
            t.contains('<').then(|| Rc::from(t))
        };
        if n.at.get() != Word::NEW && !n.is_own() {
            if self.stack[self.scope..].iter().any(|(k, _)| **k == **n) {
                return Err(format!("duplicate variable '{n}'"));
            }
            n.at.set(Word::NEW)
        }
        self.stack.push((n.name.clone(), (v, mutable, guard)));
        Ok(())
    }
    fn update_binding(&mut self, n: &Word, e: &Expr) -> R<bool> {
        if !matches!(
            e,
            Expr::Call(..) | Expr::Binary(Operator::Calc(ir::Op::Add), ..)
        ) {
            return Ok(false);
        }
        let Some(at) = self.find(n) else {
            return Ok(false);
        };
        let (old, true, _) = &self.stack[at].1 else {
            return Ok(false);
        };
        let Some((op, args)) = e.update_of(n, old.ty()) else {
            return Ok(false);
        };
        match args {
            [a] => {
                let v = [self.eval(a)?];
                self.update(at, op, &v)?
            }
            [a, b] => {
                let v = [self.eval(a)?, self.eval(b)?];
                self.update(at, op, &v)?
            }
            _ => {
                let v = self.values(args)?;
                self.update(at, op, &v)?
            }
        }
        Ok(true)
    }
    fn update(&mut self, at: usize, op: &str, operands: &[Value]) -> R<()> {
        let (old, _, guard) = &mut self.stack[at].1;
        if let (Some(ty), Some(x)) = (guard, operands.last()) {
            x.check(collection(ty).1)?
        }
        old.update(op, operands)
    }
    fn assign(&mut self, n: &Word, x: Value) -> R<()> {
        let at = self.find(n).ok_or_else(|| unknown(n))?;
        let (old, m, guard) = &mut self.stack[at].1;
        if !*m {
            return Err(format!("'{n}' is immutable, declare with var"));
        }
        x.check(guard.as_deref().unwrap_or_else(|| old.ty()))?;
        *old = x;
        Ok(())
    }
    /// Names may mean something else now.
    fn forget(&mut self) {
        self.callees.clear();
        self.jit.borrow_mut().hot.clear()
    }
    fn execute(&mut self, src: &str, echo: bool) -> R<()> {
        let known = self.stack.iter().map(|(n, _)| n.clone()).collect();
        let mut block = parser::parse_after(src, known)?;
        self.settle(&mut block)?;
        self.program(&block, echo)
    }
    /// Gives names and arguments their places, for a piece that goes on after others.
    fn settle(&self, block: &mut Block) -> R<()> {
        let old = self.structs.iter();
        names::alone(block, old.map(|(n, s)| (n.as_str(), &s.fields[..])))?;
        arguments::settle(block, &|n| {
            let own = self.functions.get(n).map(|f| arguments::Shape::function(f));
            own.or_else(|| Some(arguments::Shape::fields(&self.structs.get(n)?.fields)))
        })
    }
}
// `tai run` and built programs share this, so they cannot drift apart.
fn run_block(block: &Block, args: Vec<String>, name: &str) -> R<()> {
    let mut vm = Vm {
        args,
        ends: true,
        ..Vm::default()
    };
    let done = vm.program(block, false);
    done.and(all_printed()).map_err(|e| format!("{name}: {e}"))
}
fn all_printed() -> R<()> {
    printed().map_err(|e| e.to_string())
}
fn cli() -> R<()> {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.first().is_some_and(|cmd| cmd == "fmt") {
        return fmt::command(&args[1..]);
    }
    if args.as_slice() == ["lsp"] {
        return lsp::serve();
    }
    let bounds = bounds::take(&mut args)?;
    // What comes after `--` is for the program. Without a file the project does the same.
    if args.len() > 2 && args[0] == "run" && !args[1].starts_with('-') && args[2] == "--" {
        args.remove(2);
    }
    if args
        .first()
        .is_some_and(|s| !s.starts_with('-') && s.ends_with(".tai"))
    {
        args.insert(0, "run".into());
    }
    let project_build = args.first().is_some_and(|x| x == "build")
        && args.get(1).is_none_or(|x| x.starts_with('-'))
        && !args.iter().any(|x| x == "-o");
    if project::command(&mut args)? {
        return Ok(());
    }
    let mut vm = Vm::default();
    match args.first().map(String::as_str) {
        Some("check" | "build") => compiler::command(&args, project_build)?,
        Some("compare") => compare::command(&args[1..])?,
        Some("bench") if args.len() == 2 => {
            let block = compiler::load(&args[1])?;
            project::confine(args[1].as_ref())?;
            let mut times = vec![];
            for i in 0..10 {
                let mut runner = Vm {
                    ends: true,
                    ..Vm::default()
                };
                let start = std::time::Instant::now();
                runner.program(&block, false)?;
                if i > 0 {
                    times.push(start.elapsed())
                }
            }
            times.sort();
            eprintln!(
                "median {:.3} ms (9 samples, 1 warmup, execution only)",
                times[4].as_secs_f64() * 1000.
            );
        }
        Some("run") if args.len() >= 2 => {
            let path = &args[1];
            let block = compiler::load(path)?;
            // Behind the wall this process can start no other.
            separate::start(&modules::separated(path, &block, true)?)?;
            if bounds.sandbox {
                sandbox::enter(project::limits(path.as_ref())?, &block)?
            } else {
                project::confine(path.as_ref())?
            }
            bounds.watch()?;
            run_block(&block, args[2..].to_vec(), path).map_err(|e| editor::explain(path, e))?;
        }
        Some("--version" | "-V") => println!("Tai Core {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => {
            println!(
                "Tai Core {}\n  tai FILE.tai [ARGS...]\n  tai new NAME [--lib | --studio]\n  tai add PATH | add URL --tag TAG | fetch | audit | remove NAME\n  tai list | tree | lock [--check] | vendor [DIR]\n  tai run [--sandbox] [--max-time SECONDS] [--max-memory MB] [FILE.tai] [-- ARGS...]\n  tai check [FILE.tai] | test | bench [FILE.tai]\n  tai compare FILE.tai FILE.tai... [--min-score N] [--runs N] [-- ARGS...]\n  tai build [FILE.tai] [--native [--release]] [--app] [--sandbox] [--no-jit] [-o PATH]\n  tai fmt FILE.tai [--check | --write]\n  tai lsp\n  tai repl [--json] | --version",
                env!("CARGO_PKG_VERSION")
            );
        }
        Some("repl") if args[1..] == ["--json"] => notebook::start()?,
        None | Some("repl") => {
            println!("Tai Core {}  (:quit to exit)", env!("CARGO_PKG_VERSION"));
            loop {
                print!("tai> ");
                io::stdout().flush().map_err(|e| e.to_string())?;
                let mut s = String::new();
                if io::stdin().read_line(&mut s).map_err(|e| e.to_string())? == 0
                    || s.trim() == ":quit"
                {
                    break;
                }
                // A block or a list goes on until it is closed, or until an empty line.
                while parser::is_open(&s) {
                    print!("...> ");
                    io::stdout().flush().map_err(|e| e.to_string())?;
                    let start = s.len();
                    io::stdin().read_line(&mut s).map_err(|e| e.to_string())?;
                    if s[start..].trim().is_empty() {
                        break;
                    }
                }
                if let Err(e) = vm.execute(&s, true).and(all_printed()) {
                    eprintln!("{}", speak::error(&editor::render(&s, e)))
                }
            }
        }
        Some(other)
            if !matches!(other, "run" | "bench" | "--version" | "--help" | "repl")
                && !other.ends_with(".tai") =>
        {
            return Err(format!(
                "unknown command '{other}', see all of them with tai --help"
            ));
        }
        _ => {
            return Err(
                "usage: tai check FILE.tai | tai build FILE.tai [-o PATH] [--native [--release]] [--app] | tai run FILE.tai [ARGS...] | tai bench FILE.tai | tai compare FILE.tai FILE.tai... | tai repl | tai --version"
                    .into(),
            );
        }
    }
    Ok(())
}
fn main() {
    stack::run(start)
}
fn start() {
    pool::own();
    if separate::asked() {
        if let Err(e) = jit::check().and_then(|()| separate::serve()) {
            eprintln!("{}", speak::error(&e));
            std::process::exit(1)
        }
        return;
    }
    // A built program carries its sources; it never reads argv as `tai` commands.
    let result =
        jit::check()
            .and_then(|()| speak::check())
            .and_then(|()| match embed::load_self() {
                Some(Ok(files)) => embed::run(&files, std::env::args().skip(1).collect()),
                Some(Err(_)) => Err("embedded program is corrupt".into()),
                None => cli(),
            });
    if let Err(e) = result.and(all_printed()) {
        eprintln!("{}", speak::error(&e));
        std::process::exit(1)
    }
}

/// `sum` or `mean` of a column.
fn column_of(n: &str, df: &Frame, key: &str) -> R<Value> {
    if n == "sum" {
        df.sum_column(key)
    } else {
        stats::mean_column(df, key)
    }
}
fn server_args<'a>(n: &str, args: &'a [Expr]) -> R<(&'a Expr, Option<&'a Expr>, &'a str)> {
    match (n, args) {
        ("serve", [port, Expr::Name(key)]) => Ok((port, None, key)),
        ("serve_n", [port, count, Expr::Name(key)]) => Ok((port, Some(count), key)),
        _ => Err("expected serve(port, handler) or serve_n(port, count, handler)".into()),
    }
}

fn window_args<'a>(n: &str, args: &'a [Expr]) -> R<(&'a Expr, Option<&'a Expr>, &'a str)> {
    match (n, args) {
        ("window", [config, Expr::Name(key)]) => Ok((config, None, key)),
        ("window_test", [config, script, Expr::Name(key)]) => Ok((config, Some(script), key)),
        _ => Err("expected window(config, handler) or window_test(config, events, handler)".into()),
    }
}
