mod autograd;
mod compare;
mod data;
mod editor;
mod embed;
mod fast;
mod fmt;
mod frame;
mod html;
mod ir;
mod jit;
mod lsp;
mod math;
mod measure;
mod metal;
mod modules;
mod nn;
mod parallel;
mod sqlite;
mod tensor;
mod ui;
mod web;
include!("values.rs");
include!("output.rs");
mod compiler;
mod files;
mod parser;
mod process;
mod project;
mod stats;
mod text;
use parser::*;
use std::{
    collections::HashMap,
    io::{self, Write},
    rc::Rc,
};
// Keep short lexical scopes contiguous and reuse storage across calls and loops.
type Binding = (Value, bool, Option<Rc<str>>);
type Scope = Vec<(Rc<str>, Binding)>;
#[derive(Default)]
struct Vm {
    workers: usize,
    args: Vec<String>,
    structs: HashMap<String, Vec<(String, String)>>,
    pure: HashMap<String, fast::Pure>,
    jit: std::cell::RefCell<jit::Jit>,
    functions: HashMap<String, Rc<Function>>,
    scopes: Vec<Scope>,
    pool: Vec<Scope>,
    base: usize,
    depth: usize,
    // Inside attempt(...), a program reads the reason, so no place is added to it.
    attempts: usize,
    rng: u64,
    start: Option<std::time::Instant>,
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
impl Vm {
    fn lookup(&mut self, n: &str) -> R<&mut Binding> {
        self.scopes[self.base..]
            .iter_mut()
            .rev()
            .flat_map(|s| s.iter_mut().rev())
            .find(|(k, _)| k.as_ref() == n)
            .map(|(_, v)| v)
            .ok_or_else(|| format!("unknown variable '{n}'"))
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
            Dict(items) => {
                let mut d = Fields::new();
                for (k, e) in items {
                    if d.insert(k.clone(), self.eval(e)?).is_some() {
                        return Err(format!("duplicate key {k}"));
                    }
                }
                Ok(Value::Object(Rc::new(("Dict".into(), d))))
            }
            Field(a, k) => field(self.eval(a)?, k),
            Not(a) => Ok(Value::Bool(!self.boolean(a)?)),
            Binary(op, a, b) if op == "&&" => Ok(Value::Bool(self.boolean(a)? && self.boolean(b)?)),
            Binary(op, a, b) if op == "||" => Ok(Value::Bool(self.boolean(a)? || self.boolean(b)?)),
            Lit(v) => Ok(v.clone()),
            Name(n) => Ok(self.lookup(n)?.0.clone()),
            Binary(op, a, b) => self.eval(a)?.binary(op, self.eval(b)?),
            Array(items) => Ok(Value::Array(Rc::new(self.values(items)?.into()))),
            Index(a, i) => {
                let a = self.eval(a)?;
                let key = self.eval(i)?;
                index(a, key)
            }
            Call(n, args) => {
                if matches!(n.as_str(), "window" | "window_test") {
                    let (config, script, key) = window_args(n, args)?;
                    let f = self.functions.get(key).ok_or("unknown window handler")?;
                    if f.0.len() != 1 || f.0[0].1 != "Dict" || f.1 != "Dict" {
                        return Err("window handler must be fn handler(event: Dict) -> Dict".into());
                    }
                    let config = self.eval(config)?;
                    let script = script.map(|v| self.eval(v)).transpose()?;
                    return ui::run(config, script, |event| {
                        self.eval(&Call(key.to_owned(), vec![Lit(event)]))
                    });
                }
                if matches!(n.as_str(), "serve" | "serve_n") {
                    let (port, count, key) = server_args(n, args)?;
                    let f = self.functions.get(key).ok_or("unknown HTTP handler")?;
                    if f.0.len() != 1 || f.0[0].1 != "Dict" || f.1 != "Dict" {
                        return Err("HTTP handler must be fn handler(req: Dict) -> Dict".into());
                    }
                    let port = self.eval(port)?.int()?;
                    let count = count.map(|e| self.eval(e)?.int()).transpose()?;
                    return web::serve(port, count, |req| {
                        self.eval(&Call(key.to_owned(), vec![Lit(req)]))
                    });
                }
                if n == "parallel_map" {
                    let [a, b, Name(key)] = args.as_slice() else {
                        return Err("expected parallel_map(start, end, function)".into());
                    };
                    let plan = self
                        .functions
                        .get(key)
                        .and_then(|f| ir::Plan::mapper(f))
                        .ok_or("parallel_map requires a pure arithmetic Int -> Int function")?;
                    let start = self.eval(a)?.int()?;
                    let end = self.eval(b)?.int()?;
                    return plan.map(start, end, self.workers);
                }
                if n == "attempt" {
                    let [e] = args.as_slice() else {
                        return Err("attempt expects one expression".into());
                    };
                    self.attempts += 1;
                    let result = self.eval(e);
                    self.attempts -= 1;
                    return Ok(data::result(result));
                }
                if matches!(n.as_str(), "sum" | "mean")
                    && !self.functions.contains_key(n)
                    && !self.structs.contains_key(n)
                    && let Some((base, key)) = column_read(args)
                    && let Value::Frame(df) = &self.lookup(base)?.0
                {
                    return if n == "sum" {
                        df.sum_column(key)
                    } else {
                        stats::mean_column(df, key)
                    };
                }
                let v = self.values(args)?;
                if sqlite::signature(n).is_some() {
                    return sqlite::call(n, &v);
                }
                if html::known(n) {
                    return html::call(n, &v);
                }
                if n == "csv_rows" || data::signature(n).is_some() {
                    return data::call(n, &v, &self.args);
                }
                if let Some(schema) = self.structs.get(n) {
                    if schema.len() != v.len() {
                        return Err(format!("{n} expects {} fields", schema.len()));
                    }
                    let mut fields = Fields::new();
                    for ((k, t), val) in schema.iter().zip(v) {
                        val.check(t)?;
                        fields.insert(k.clone(), val);
                    }
                    return Ok(Value::Object(Rc::new((n.clone(), fields))));
                }
                if let (Some(f), [Value::Int(x)]) = (self.pure.get(n), v.as_slice()) {
                    return Ok(Value::Int(f.run(&self.jit, *x, self.depth + 1)?));
                }
                if !self.functions.contains_key(n) {
                    if frame::signature(n).is_some() {
                        return frame::call(n, &v, self.workers);
                    }
                    if nn::signature(n, v.len()).is_some()
                        || (n == "predict" && matches!(v.first(), Some(Value::Model(_))))
                    {
                        return nn::call(n, &v, self);
                    }
                    if stats::signature(n).is_some() {
                        return stats::call(n, &v);
                    }
                    if text::signature(n).is_some() {
                        return text::call(n, &v);
                    }
                    if files::signature(n).is_some() {
                        return files::call(n, &v);
                    }
                    if process::signature(n).is_some() {
                        return process::call(n, &v);
                    }
                    return self.standard(n, &v);
                }

                let f = self
                    .functions
                    .get(n)
                    .ok_or_else(|| format!("unknown function '{n}'"))?
                    .clone();
                if f.0.len() != v.len() {
                    return Err(format!("{n} expects {} arguments", f.0.len()));
                }
                if self.depth >= 128 {
                    return Err("call depth exceeded".into());
                }
                let mut scope = self.pool.pop().unwrap_or_default();
                for ((k, t), x) in f.0.iter().zip(v) {
                    x.check(t)?;
                    scope.push((k.clone(), (x, false, None)));
                }
                let outer = std::mem::replace(&mut self.base, self.scopes.len());
                self.depth += 1;
                let result = self.nested(&f.2, scope);
                self.depth -= 1;
                self.base = outer;
                let x = match result.map_err(|e| self.placed(e, |e| f.annotate(e)))? {
                    Flow::Return(x) => x,
                    _ => Value::Unit,
                };
                x.check(&f.1)?;
                Ok(x)
            }
        }
    }
    fn values(&mut self, v: &[Expr]) -> R<Vec<Value>> {
        v.iter().map(|e| self.eval(e)).collect()
    }
    fn nested(&mut self, b: &Block, s: Scope) -> R<Flow> {
        self.scopes.push(s);
        let r = self.run(b, false);
        let mut scope = self.scopes.pop().unwrap();
        scope.clear();
        self.pool.push(scope);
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
                if self.functions.contains_key(n)
                    || matches!(n.as_str(), "DataFrame" | "CsvScan" | "Missing")
                    || self.structs.contains_key(n)
                    || matches!(
                        n.as_str(),
                        "parallel_map"
                            | "csv_rows"
                            | "serve"
                            | "serve_n"
                            | "window"
                            | "window_test"
                    )
                    || sqlite::signature(n).is_some()
                    || html::known(n)
                    || data::signature(n).is_some()
                    || math::BUILTINS.contains(&n.as_str())
                    || matches!(
                        n.as_str(),
                        "len"
                            | "print"
                            | "has"
                            | "put"
                            | "push"
                            | "set_at"
                            | "Dict"
                            | "Int"
                            | "String"
                            | "Bool"
                            | "Array"
                            | "Matrix"
                            | "Tensor"
                            | "Model"
                            | "Layer"
                            | "Float32"
                            | "Float64"
                            | "Unit"
                            | "ReadTask"
                            | "Database"
                    )
                {
                    return Err(format!("duplicate or reserved name {n}"));
                }
                self.structs.insert(n.clone(), fields.clone());
            }
            Def(n, f) => {
                if matches!(
                    n.as_str(),
                    "parallel_map" | "csv_rows" | "serve" | "serve_n" | "window" | "window_test"
                ) || sqlite::signature(n).is_some()
                    || html::known(n)
                    || data::signature(n).is_some()
                    || math::BUILTINS.contains(&n.as_str())
                    || matches!(
                        n.as_str(),
                        "len" | "print" | "put" | "push" | "set_at" | "has"
                    )
                    || self.structs.contains_key(n)
                    || self.functions.contains_key(n)
                {
                    return Err(format!("duplicate function '{n}'"));
                }
                if let Some(code) = fast::Pure::compile(self, n, f) {
                    self.pure.insert(n.clone(), code);
                }
                self.functions.insert(n.clone(), Rc::new(f.clone()));
            }
            Bind(n, m, t, e) => {
                if !m && t.is_empty() && self.update_binding(n, e)? {
                    return Ok(Flow::Next);
                }
                let v = self.eval(e)?;
                v.check(t)?;
                if !m && t.is_empty() && self.lookup(n).is_ok() {
                    self.assign(n, v)?
                } else {
                    let guard = if t.is_empty() && matches!(v, Value::Array(_) | Value::Object(_)) {
                        match e {
                            Expr::Name(key) => self.read(key).and_then(|binding| binding.2.clone()),
                            Expr::Call(key, _) if key == "parallel_map" => {
                                Some(Rc::from("Array<Int>"))
                            }
                            Expr::Call(key, _) => data::signature(key)
                                .map(|s| s.1)
                                .or_else(|| self.functions.get(key).map(|f| f.1.as_str()))
                                .filter(|ty| ty.contains('<'))
                                .map(Rc::from),
                            _ => None,
                        }
                    } else {
                        t.contains('<').then(|| Rc::from(t.as_str()))
                    };
                    let scope = self.scopes.last_mut().unwrap();
                    if scope.iter().any(|(k, _)| k.as_ref() == n) {
                        return Err(format!("duplicate variable '{n}'"));
                    }
                    scope.push((n.as_str().into(), (v, *m, guard)));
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
                    println!("{}", x.show())
                }
            }
            If(c, a, b) => {
                let c = self.boolean(c)?;
                if !c && b.is_empty() {
                    return Ok(Flow::Next);
                }
                let scope = self.pool.pop().unwrap_or_default();
                return self.nested(if c { a } else { b }, scope);
            }
            While(id, c, b) => {
                let mut rounds = 0u64;
                while self.boolean(c)? {
                    let scope = self.pool.pop().unwrap_or_default();
                    match self.nested(b, scope)? {
                        Flow::Next | Flow::Continue => {}
                        Flow::Break => break,
                        done => return Ok(done),
                    }
                    rounds += 1;
                    if rounds == 32 && self.fast_while(id, c, b) {
                        break;
                    }
                }
            }
            Each(n, source, b) => {
                if let Some(path) = source.csv_path()? {
                    for row in data::rows(self.eval(path)?)? {
                        let mut scope = self.pool.pop().unwrap_or_default();
                        scope.push((n.clone(), (row?, false, None)));
                        match self.nested(b, scope)? {
                            Flow::Next | Flow::Continue => {}
                            Flow::Break => break,
                            done => return Ok(done),
                        }
                    }
                } else {
                    let xs = match self.eval(source)? {
                        Value::Array(xs) => xs,
                        x => return Err(x.unexpected("Array")),
                    };
                    if self.fast_loop(n, &(0..xs.len() as i64), ir::Over::Array(&xs), b)? {
                        return Ok(Flow::Next);
                    }
                    for x in xs.iter() {
                        let mut scope = self.pool.pop().unwrap_or_default();
                        scope.push((n.clone(), (x, false, None)));
                        match self.nested(b, scope)? {
                            Flow::Next | Flow::Continue => {}
                            Flow::Break => break,
                            done => return Ok(done),
                        }
                    }
                }
            }
            For(n, a, z, b) => {
                let range = self.eval(a)?.int()?..self.eval(z)?.int()?;
                if self.fast_loop(n, &range, ir::Over::Range, b)? {
                    return Ok(Flow::Next);
                }
                for i in range {
                    let mut scope = self.pool.pop().unwrap_or_default();
                    scope.push((n.clone(), (Value::Int(i), false, None)));
                    match self.nested(b, scope)? {
                        Flow::Next | Flow::Continue => {}
                        Flow::Break => break,
                        done => return Ok(done),
                    }
                }
            }
        }
        Ok(Flow::Next)
    }
    fn update_binding(&mut self, n: &str, e: &Expr) -> R<bool> {
        let Ok((old, true, _)) = self.lookup(n) else {
            return Ok(false);
        };
        let Some((op, args)) = e.update_of(n, old.ty()) else {
            return Ok(false);
        };
        let operands = self.values(args)?;
        let (old, _, guard) = self.lookup(n)?;
        if let (Some(ty), Some(x)) = (guard, operands.last()) {
            x.check(collection(ty).1)?
        }
        old.update(op, &operands)?;
        Ok(true)
    }
    fn assign(&mut self, n: &str, x: Value) -> R<()> {
        let (old, m, guard) = self.lookup(n)?;
        if !*m {
            return Err(format!("'{n}' is immutable, declare with var"));
        }
        x.check(guard.as_deref().unwrap_or_else(|| old.ty()))?;
        *old = x;
        Ok(())
    }
    fn execute(&mut self, src: &str, echo: bool) -> R<()> {
        if self.scopes.is_empty() {
            self.scopes.push(Scope::new())
        }
        self.program(&parse(src)?, echo)
    }
}
// `tai run` and built programs share this, so they cannot drift apart.
fn run_block(block: &Block, args: Vec<String>, name: &str) -> R<()> {
    let mut vm = Vm {
        args,
        ..Vm::default()
    };
    vm.scopes.push(Scope::new());
    vm.program(block, false).map_err(|e| format!("{name}: {e}"))
}
fn cli() -> R<()> {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.first().is_some_and(|cmd| cmd == "fmt") {
        return fmt::command(&args[1..]);
    }
    if args.as_slice() == ["lsp"] {
        return lsp::serve();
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
            let block = modules::load(&args[1])?;
            let mut times = vec![];
            for i in 0..10 {
                let mut runner = Vm::default();
                runner.scopes.push(Scope::new());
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
            modules::load(path)
                .and_then(|block| run_block(&block, args[2..].to_vec(), path))
                .map_err(|e| editor::explain(path, e))?;
        }
        Some("--version" | "-V") => println!("Tai Core {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => {
            println!(
                "Tai Core {}\n  tai FILE.tai [ARGS...]\n  tai new NAME [--lib | --studio]\n  tai add PATH | remove NAME | list | tree | lock [--check] | vendor [DIR]\n  tai run [FILE.tai] [-- ARGS...]\n  tai check [FILE.tai] | test | bench [FILE.tai]\n  tai compare FILE.tai FILE.tai... [--min-score N] [--runs N] [-- ARGS...]\n  tai build [FILE.tai] [--native [--release]] [--app] [-o PATH]\n  tai fmt FILE.tai [--check | --write]\n  tai lsp\n  tai repl | --version",
                env!("CARGO_PKG_VERSION")
            );
        }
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
                if let Err(e) = vm.execute(&s, true) {
                    eprintln!("error: {}", editor::render(&s, e))
                }
            }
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
// Debug VM frames are larger than optimized frames. Linux has no portable
// linker flag for increasing the initial thread stack.
#[cfg(all(target_os = "linux", debug_assertions))]
fn main() {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(start)
        .unwrap()
        .join()
        .unwrap();
}
#[cfg(not(all(target_os = "linux", debug_assertions)))]
fn main() {
    start()
}
fn start() {
    // A built program carries its sources; it never reads argv as `tai` commands.
    let result = jit::check().and_then(|()| match embed::load_self() {
        Some(Ok(files)) => embed::run(&files, std::env::args().skip(1).collect()),
        Some(Err(_)) => Err("embedded program is corrupt".into()),
        None => cli(),
    });
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1)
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
