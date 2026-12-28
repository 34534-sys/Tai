// What is wrong in a program before any of it runs: names, types and counts of arguments.
//
// The type of an expression is what a program would write for it. An empty text means that
// only running the program can tell. All types are parts of the program or of Tai itself, so
// that nothing is copied to check it.
use super::*;
use quick::{HashMap, HashSet};
use std::cell::{Cell, RefCell};
mod sql;

/// Checks a whole program.
///
/// Definitions come before every other statement, as in the interpreter. Bodies are checked
/// callees first, because a caller finds out more from a function already seen. The first
/// mistake in source order is still the one reported.
pub fn program(b: &Block) -> R<()> {
    notes(b, false).map(|_| ())
}
/// The same, and gives what is correct but likely not what somebody wants. In a `strict`
/// program, one with `[permissions]`, a statement for a database that a value could change is
/// a mistake.
pub fn notes(b: &Block, strict: bool) -> R<Vec<String>> {
    let sql = |n: &str| n.starts_with("db_");
    let has_sql = parser::may_have_any(sql) && compiler::calls_where(b, &mut { sql });
    let mut checker = Checker {
        has_sql,
        ..Checker::default()
    };
    checker.program(b)?;
    let mut notes = checker.sql_notes.into_inner();
    notes.sort_by_key(|(line, _)| *line);
    if strict && !notes.is_empty() {
        return Err(notes.swap_remove(0).1);
    }
    notes.append(&mut checker.notes.into_inner());
    notes.sort_by_key(|(line, _)| *line);
    Ok(notes.into_iter().map(|(_, note)| note).collect())
}
/// What a program writes with Tensor in place of a function of Matrix. `matmul` and `sum` take a Tensor too.
fn in_place_of(n: &str) -> Option<&'static str> {
    Some(match n {
        "matrix" => "tensor(rows)",
        "zeros" => "tensor_fill([rows, cols], 0.0)",
        "fill" => "tensor_fill([rows, cols], value)",
        "at" => "tensor_at(x, [row, col])",
        _ => return None,
    })
}
/// What to say about a whole number that lost its fraction on the way to a decimal.
pub fn lost_fraction(e: &Expr) -> Option<String> {
    let Expr::Binary(Operator::Calc(ir::Op::Div), a, b) = e else {
        return None;
    };
    let shown = |e: &Expr| match e {
        Expr::Name(n) => Some(n.to_string()),
        Expr::Lit(Value::Int(x)) => Some(x.to_string()),
        _ => None,
    };
    let (left, right) = match (&**a, &**b) {
        (Expr::Lit(Value::Int(a)), Expr::Lit(Value::Int(b))) if b == &0 || a % b == 0 => {
            return None;
        }
        (a, Expr::Lit(Value::Int(b))) => (shown(a), format!("{b}.0")),
        (a, b) => (
            shown(a),
            format!("f64({})", shown(b).unwrap_or("...".into())),
        ),
    };
    let left = left.unwrap_or("...".into());
    Some(format!(
        "Int / Int drops the fraction, to keep it write {left} / {right}"
    ))
}
/// The types of the parameters, and the one of the result.
type Signature<'a> = (Vec<&'a str>, &'a str);
struct Known<'a> {
    ty: &'a str,
    mutable: bool,
    /// Always the same whole numbers.
    ints: bool,
    /// Whether a text in it may come from outside, and whether it was joined with one. See
    /// `sql`.
    open: Cell<bool>,
    joined: Cell<bool>,
}
#[derive(Default)]
struct Checker<'a> {
    /// The variables of each block, innermost last.
    scopes: Vec<HashMap<&'a str, Known<'a>>>,
    /// Functions, and structs with their fields.
    defs: HashMap<&'a str, Signature<'a>>,
    schemas: HashMap<&'a str, &'a [(Rc<str>, String)]>,
    /// The cases of each `enum`.
    enums: HashMap<&'a str, Vec<&'a str>>,
    /// How many arguments functions need whose last ones have a value already.
    least: HashMap<&'a str, usize>,
    /// Functions of one expression without calls.
    formulas: HashMap<&'a str, &'a Function>,
    /// Functions that `parallel_map` takes.
    mappers: HashSet<&'a str>,
    /// Functions without types that give an Int for each Int.
    whole: HashSet<&'a str>,
    /// The type that `return` must have.
    returns: Option<&'a str>,
    /// The line of the statement, for notes.
    line: Cell<usize>,
    notes: RefCell<Vec<(usize, String)>>,
    /// Whether the program uses a database at all.
    has_sql: bool,
    sql: RefCell<sql::Found<'a>>,
    sql_notes: RefCell<Vec<(usize, String)>>,
}

/// Whether all of it is about whole numbers when the arguments are.
fn only_ints(name: &str, block: &Block) -> bool {
    fn int(name: &str, e: &Expr) -> bool {
        match e {
            Expr::Lit(Value::Int(_)) | Expr::Name(_) => true,
            Expr::Call(n, args) => n == name && args.iter().all(|a| int(name, a)),
            Expr::Binary(Operator::Calc(_), a, b) => int(name, a) && int(name, b),
            _ => false,
        }
    }
    block.iter().all(|(_, s)| match s {
        Stmt::Return(e) => int(name, e),
        Stmt::If(Expr::Binary(Operator::Test(_), a, b), yes, no) => {
            int(name, a) && int(name, b) && only_ints(name, yes) && only_ints(name, no)
        }
        _ => false,
    })
}
/// The type of a formula is found again at each call. There are no calls in it, so that this
/// comes to an end.
fn formula(e: &Expr) -> bool {
    match e {
        Expr::Lit(_) | Expr::Name(_) => true,
        Expr::Binary(_, a, b) => formula(a) && formula(b),
        Expr::Not(x) => formula(x),
        _ => false,
    }
}
fn result_type<'a>(f: &'a Function, types: &[&'a str]) -> R<&'a str> {
    let mut local = Checker::default();
    local.scopes.push(HashMap::default());
    for ((name, ty), actual) in f.0.iter().zip(types) {
        local.declare(name, if ty.is_empty() { actual } else { ty }, false)?;
    }
    let Stmt::Return(e) = &f.2[0].1 else {
        unreachable!()
    };
    let t = local.expression(e)?;
    fits(t, &f.1)?;
    Ok(t)
}
fn fits(t: &str, expected: &str) -> R<()> {
    if t.is_empty()
        || expected.is_empty()
        || t == expected
        || parser::case_of(expected).is_some_and(|x| x.0 == t)
        || (collection(t).0 == collection(expected).0
            && (!t.contains('<') || !expected.contains('<')))
        || (expected == "number" && matches!(t, "Int" | "Float32" | "Float64"))
    {
        Ok(())
    } else {
        Err(format!("expected {expected}, got {t}"))
    }
}
/// The type of an Array or Dict after `xs[i] = v`.
fn set_item(all: &str, place: &str) -> R<&'static str> {
    match collection(all).0 {
        "Array" if matches!(place, "Int" | "") => Ok("Array"),
        "Array" => Err(format!("a place in an Array is an Int, got {place}")),
        "Dict" if matches!(place, "String" | "") => Ok("Dict"),
        "Dict" => Err(format!("a name in a Dict is a String, got {place}")),
        "" => Ok(""),
        "String" => Err("the letters of a String do not change, make a new String".into()),
        t => Err(format!("[ ] = changes an Array or Dict, got {t}")),
    }
}
/// What a built-in function takes and gives, for arguments of these types.
pub fn signature(n: &str, args: &[&str]) -> Option<(&'static [&'static str], &'static str)> {
    Some(if let Some(known) = higher::signature(n, args) {
        known
    } else if n == "predict" && args.first().is_some_and(|a| *a == "Model" || a.is_empty()) {
        if args[0].is_empty() {
            (&["", ""], "")
        } else {
            (&["Model", ""], "Tensor")
        }
    } else if let Some(sig) = nn::signature(n, args.len())
        .or_else(|| sqlite::signature(n))
        .or_else(|| html::signature(n, args.len()))
        .or_else(|| data::signature(n))
        .or_else(|| stats::signature(n))
        .or_else(|| text::signature(n))
        .or_else(|| lists::signature(n, args.len()))
        .or_else(|| bits::signature(n, args.len()))
        .or_else(|| chart::signature(n))
        .or_else(|| secret::signature(n))
        .or_else(|| separate::signature(n))
        .or_else(|| pictures::signature(n))
        .or_else(|| files::signature(n))
        .or_else(|| process::signature(n))
        .or_else(|| frame::signature(n))
    {
        sig
    } else {
        match n {
            "len" => (&[""], "Int"),
            "has" => (&["", "String"], "Bool"),
            "push" => (&["Array", ""], "Array"),
            "set_at" => (&["Array", "Int", ""], "Array"),
            "put" => (&["Dict", "String", ""], "Dict"),
            "matrix" => (&["Array"], "Matrix"),
            "at" => (&["Matrix", "Int", "Int"], "Float32"),
            "zeros" => (&["Int", "Int"], "Matrix"),
            "fill" => (&["Int", "Int", "number"], "Matrix"),
            "cpu_count" | "workers" => (&[], "Int"),
            "set_workers" => (&["Int"], "Unit"),
            "step" => (&["Tensor", "number"], "Float64"),
            "parameter" => (&[""], "Tensor"),
            "grad" | "detach" | "tensor_sum" | "tensor_mean" => (&["Tensor"], "Tensor"),
            "backward" | "zero_grad" => (&["Tensor"], "Unit"),
            "update" => (&["Tensor", "number"], "Unit"),
            "mse" => (&["Tensor", "Tensor"], "Tensor"),
            "set_device" => (&["String"], "Unit"),
            "metal_available" => (&[], "Bool"),
            "device" | "last_backend" => (&[], "String"),
            "to_cpu" | "to_metal" => (&["Tensor"], "Tensor"),
            "tensor" => (&["Array"], "Tensor"),
            "shape" => (&["Tensor"], "Array<Int>"),
            "flatten" => (&["Tensor"], "Array<Float64>"),
            "reshape" => (&["Tensor", "Array"], "Tensor"),
            "tensor_at" => (&["Tensor", "Array"], "Float32"),
            "tensor_fill" => (&["Array", "number"], "Tensor"),
            "transpose" | "relu" => (&["Tensor"], "Tensor"),
            "matmul" if args.contains(&"Tensor") => (&["Tensor", "Tensor"], "Tensor"),
            "matmul" if args.iter().all(|t| t.is_empty()) => (&["", ""], ""),
            "matmul" => (&["Matrix", "Matrix"], "Matrix"),
            "dot" => (&["Array", "Array"], "Float64"),
            "vadd" => (&["Array", "Array"], "Array"),
            "sum" => (&[""], "Float64"),
            "seed" => (&["Int"], "Unit"),
            "clock_ms" | "random" => (&[], "Float64"),
            "pow" => (&["number", "number"], "Float64"),
            "f32" => (&["number"], "Float32"),
            _ if math::BUILTINS.contains(&n) => (&["number"], "Float64"),
            _ => return None,
        }
    })
}
/// The type of what a built-in function gives.
fn builtin(n: &str, args: &[&str]) -> R<&'static str> {
    if let (SET_ITEM, [all, place, _]) = (n, args) {
        return set_item(all, place);
    }
    match (n, args) {
        (parser::PAIRS, [all]) => {
            return Ok(match collection(all).0 {
                "Array" | "" => "Array",
                "Dict" => "Array<String>",
                t => return Err(format!("expected Array, got {t}")),
            });
        }
        (parser::PAIR_KEY, [all, ..]) => {
            return Ok(match collection(all).0 {
                "Array" => "Int",
                "Dict" => "String",
                _ => "",
            });
        }
        (parser::PAIR_VALUE, _) => return Ok(""),
        _ => {}
    }
    if n == "print" {
        return Ok("Unit");
    }
    let unknown = || format!("unknown function '{n}'");
    let (signature, result) = signature(n, args).ok_or_else(unknown)?;
    // A condition or a calculation with more than one operator is one Array.
    let formula = matches!((n, args), ("filter", [_, f]) | ("mutate", [_, _, f]) if collection(f).0 == "Array");
    if formula {
        let table = args[0];
        return match table {
            "CsvScan" => Ok("CsvScan"),
            "" => Ok(""),
            _ => fits(table, "DataFrame").map(|()| "DataFrame"),
        };
    }
    if args.len() != signature.len() {
        return Err(format!("{n} expects {} arguments", signature.len()));
    }
    if let Some(e) = args.first().and_then(|t| text::misuse(n, t)) {
        return Err(e);
    }
    let scan = args.first() == Some(&"CsvScan");
    let deferred = frame::deferred(n);
    for (i, (a, t)) in args.iter().zip(signature).enumerate() {
        if i == 0 && scan && (deferred || n == "summarize") {
            continue;
        }
        if ((matches!(n, "group_by" | "arrange") && i == 1) || (frame::is_join(n) && i == 2))
            && collection(a).0 == "Array"
        {
            continue;
        }
        fits(a, t)?
    }
    if let Some(t) = args.first()
        && !t.is_empty()
    {
        let t = collection(t).0;
        if n == "parameter" && !matches!(t, "Int" | "Float32" | "Float64" | "Tensor" | "Array") {
            return Err("parameter expects a number, array or Tensor".into());
        }
        if n == "has" && matches!(t, "String" | "Array") {
            return Err(format!("has cannot accept {t}"));
        }
        if n == "sum" && !matches!(t, "Array" | "Matrix" | "Tensor") {
            return Err("sum expects Array, Matrix or Tensor".into());
        }
        if matches!(n, "len" | "has")
            && matches!(
                t,
                "Int"
                    | "Float32"
                    | "Float64"
                    | "Bool"
                    | "Unit"
                    | "ReadTask"
                    | "Database"
                    | "Secret"
                    | "Matrix"
                    | "Tensor"
                    | "Model"
                    | "Layer"
                    | "CsvScan"
            )
        {
            return Err(format!("{n} cannot accept {t}"));
        }
    }
    if n == "contains" {
        match collection(args[0]).0 {
            "" | "Array" => (),
            "String" => fits(args[1], "String")?,
            t => return Err(format!("contains expects String or Array, got {t}")),
        }
    }
    // The largest of some whole numbers is one too.
    if let ("max" | "min", [first, _, ..]) = (n, args)
        && args.iter().all(|a| a == first)
    {
        return Ok(["Int", "Float64", "String", "Bool"]
            .into_iter()
            .find(|t| t == first)
            .unwrap_or(""));
    }
    if deferred && scan {
        return Ok("CsvScan");
    }
    if deferred && args[0].is_empty() {
        return Ok("");
    }
    Ok(result)
}
impl<'a> Checker<'a> {
    fn var(&self, n: &str) -> Option<&Known<'a>> {
        self.scopes.iter().rev().find_map(|s| s.get(n))
    }
    fn declare(&mut self, n: &'a str, ty: &'a str, mutable: bool) -> R<&mut Known<'a>> {
        use std::collections::hash_map::Entry;
        let new = Known {
            ty,
            mutable,
            ints: false,
            open: Cell::new(true),
            joined: Cell::new(false),
        };
        match self.scopes.last_mut().expect("a block").entry(n) {
            Entry::Vacant(place) => Ok(place.insert(new)),
            Entry::Occupied(_) => Err(format!("duplicate variable '{n}'")),
        }
    }
    fn valid(&self, t: &str) -> R<()> {
        if t.contains('<') {
            return self.valid(collection(t).1);
        }
        if t.is_empty() || built_in_type(t) || t == secret::TYPE || self.has_type(t) {
            Ok(())
        } else {
            Err(format!("unknown type {t}"))
        }
    }
    /// Whether the program has a type of its own with this name.
    fn has_type(&self, t: &str) -> bool {
        self.schemas.contains_key(t) || self.enums.contains_key(t)
    }
    /// What the program says about the elements must be true of those in an array or Dict.
    fn elements(&self, e: &'a Expr, expected: &str) -> R<()> {
        let elem = collection(expected).1;
        if !elem.is_empty() {
            match e {
                Expr::Array(xs) => {
                    for x in xs {
                        fits(self.expression(x)?, elem)?
                    }
                }
                Expr::Dict(xs) => {
                    for (_, x) in xs {
                        fits(self.expression(x)?, elem)?
                    }
                }
                _ => (),
            }
        }
        Ok(())
    }
    fn expression(&self, e: &'a Expr) -> R<&'a str> {
        use Expr::*;
        Ok(match e {
            Lit(v) => v.ty(),
            Name(n) => match self.var(n) {
                Some(v) => v.ty,
                None => return Err(unknown(n)),
            },
            Not(e) => {
                fits(self.expression(e)?, "Bool")?;
                "Bool"
            }
            Array(items) => {
                for x in items {
                    self.expression(x)?;
                }
                "Array"
            }
            Dict(items) => {
                let mut seen = HashSet::default();
                for (i, (k, x)) in items.iter().enumerate() {
                    // Looking is quicker than a set for the few names that most have.
                    let twice = if items.len() <= 8 {
                        items[..i].iter().any(|(other, _)| other == k)
                    } else {
                        !seen.insert(k)
                    };
                    if twice {
                        return Err(format!("duplicate key {k}"));
                    }
                    self.expression(x)?;
                }
                "Dict"
            }
            Field(a, k) => {
                let t = self.expression(a)?;
                if t.is_empty() || t == "DataFrame" || collection(t).0 == "Dict" {
                    return Ok(collection(t).1);
                }
                if self.enums.contains_key(t) {
                    return Err(no_field(t, k));
                }
                let schema = self.schemas.get(t);
                let field = schema.and_then(|s| s.iter().find(|(n, _)| **n == **k));
                match field {
                    Some((_, ty)) => ty,
                    None => return Err(format!("{t} has no field {k}")),
                }
            }
            Index(a, i) => {
                let (t, u) = (self.expression(a)?, self.expression(i)?);
                if let Name(n) = &**a
                    && self.var(n).is_some_and(|v| v.ints)
                {
                    fits(u, "Int")?;
                    return Ok("Int");
                }
                match collection(t).0 {
                    "Array" | "String" => fits(u, "Int")?,
                    "" => (),
                    "DataFrame" if u == "Int" => {
                        return Err("expected the name of a column, got Int".into());
                    }
                    "Dict" | "DataFrame" => fits(u, "String")?,
                    _ if self.schemas.contains_key(t) => fits(u, "String")?,
                    _ => return Err(format!("cannot index {t}")),
                }
                if t == "String" { t } else { collection(t).1 }
            }
            Fn(n, taken) => {
                for x in taken {
                    self.expression(x)?;
                }
                // The parser only knows the text around this.
                if let Some(v) = self.var(n) {
                    return Ok(v.ty);
                }
                self.can_be_value(n)?;
                "fn"
            }
            Apply(f, n, args) => {
                let t = self.expression(f)?;
                if !matches!(t, "" | "fn") && !n.is_empty() {
                    return self.call(n, args);
                }
                fits(t, "fn")?;
                for x in args {
                    self.expression(x)?;
                }
                ""
            }
            Named(k, _) => return Err(format!("'{k}' has no place here")),
            Binary(op, a, b) => {
                let (t, u) = (self.expression(a)?, self.expression(b)?);
                if matches!(op, Operator::Calc(_)) {
                    for (e, t, other) in [(a, t, u), (b, u, t)] {
                        if t == "Int" && matches!(other, "Float32" | "Float64") {
                            self.keeps_fraction(e)
                        }
                    }
                }
                self.binary(*op, t, u)?
            }
            Call(n, args) => self.call(n, args)?,
        })
    }
    /// Makes a note about a statement like `sort(xs)`, which changes nothing.
    fn unused(&self, e: &Expr) {
        let Expr::Call(n, args) = e else { return };
        let new = matches!(
            &*n.name,
            "sort" | "push" | "put" | "set_at" | "slice" | "upper" | "lower" | "trim" | "replace"
        );
        let table = frame::deferred(n) || matches!(&*n.name, "arrange" | "head" | "summarize");
        if !(new || table) || self.defs.contains_key(&*n.name) {
            return;
        }
        let note = match args.first() {
            Some(Expr::Name(x)) if table => {
                format!(
                    "{n} gives a new table and leaves {x} as it is, write {x} = {x} |> {n}(...)"
                )
            }
            Some(Expr::Name(x)) if args.len() == 1 => {
                format!("{n} gives a new value and leaves {x} as it is, write {x} = {n}({x})")
            }
            Some(Expr::Name(x)) => {
                format!("{n} gives a new value and leaves {x} as it is, write {x} = {n}({x}, ...)")
            }
            _ => format!("nothing uses the result of {n}, give it a name or print it"),
        };
        let line = self.line.get();
        self.notes.borrow_mut().push((line, at_line(&line, note)))
    }
    /// Makes a note when a whole number that becomes a decimal had a fraction before.
    fn keeps_fraction(&self, e: &Expr) {
        if let Some(note) = lost_fraction(e) {
            self.once(note)
        }
    }
    /// Makes a note about this line, unless it has the same one.
    fn once(&self, note: String) {
        let note = (self.line.get(), at_line(&self.line.get(), note));
        let mut all = self.notes.borrow_mut();
        if !all.contains(&note) {
            all.push(note)
        }
    }
    fn binary(&self, op: Operator, t: &str, u: &str) -> R<&'static str> {
        let (add, equal) = match op {
            Operator::And | Operator::Or => {
                fits(t, "Bool")?;
                fits(u, "Bool")?;
                return Ok("Bool");
            }
            Operator::Calc(op) => (op == ir::Op::Add, false),
            Operator::Test(op) => (false, matches!(op, ir::Test::Equal | ir::Test::NotEqual)),
        };
        let compares = matches!(op, Operator::Test(_));
        if t == "Int" && u == "Int" {
            return Ok(if compares { "Bool" } else { "Int" });
        }
        if equal {
            return Ok("Bool");
        }
        if t == "Tensor" || u == "Tensor" {
            if compares || op.text() == "%" {
                return Err("invalid tensor operator".into());
            }
            if t != "Tensor" {
                fits(t, "number")?
            }
            if u != "Tensor" {
                fits(u, "number")?
            }
            return Ok("Tensor");
        }
        if t.is_empty() || u.is_empty() {
            return Ok(if compares { "Bool" } else { "" });
        }
        // As at run time, joining text needs text on both sides.
        let text = add && (t == "String" || u == "String");
        let wanted = if text { "String" } else { "number" };
        fits(t, wanted)?;
        fits(u, wanted)?;
        Ok(if compares {
            "Bool"
        } else if text {
            "String"
        } else if t == "Float64" || u == "Float64" {
            "Float64"
        } else {
            "Float32"
        })
    }
    /// Whether a function with this name can go where values go.
    fn can_be_value(&self, n: &str) -> R<()> {
        if self.defs.contains_key(n) {
            return Ok(());
        }
        if n == "fail" || !is_built_in(n) {
            return Err(unknown(n));
        }
        only_called(n).map_or(Ok(()), Err)
    }
    /// Reports a function without its `(...)` where somebody wants what it gives.
    fn wants_result(&self, e: &Expr) -> R<()> {
        match e {
            Expr::Fn(n, _) if !n.contains('#') && self.var(n).is_none() => Err(unknown(n)),
            _ => Ok(()),
        }
    }
    /// How many arguments a function that is a value takes, at least and at most. None: only
    /// running the program tells.
    fn takes(&self, f: &Expr) -> Option<(&'a str, usize, usize)> {
        let Expr::Fn(n, taken) = f else { return None };
        if self.var(n).is_some() {
            return None;
        }
        let (name, (all, _)) = self.defs.get_key_value(&*n.name)?;
        let least = self.least.get(name).copied().unwrap_or(all.len());
        Some((name, least - taken.len(), all.len() - taken.len()))
    }
    /// The function that a window or a server calls, which takes a Dict and gives one.
    fn handler(&self, key: &str, what: &str, inputs: &str) -> R<()> {
        let (args, result) = self
            .defs
            .get(key)
            .ok_or_else(|| format!("unknown function '{key}'"))?;
        // Without types it is looked at when it runs.
        let fine = |t: &str| matches!(t, "Dict" | "");
        if self.schemas.contains_key(key) || args.len() != 1 || !fine(args[0]) || !fine(result) {
            return Err(format!(
                "{what} handler must be fn {key}({inputs}: Dict) -> Dict"
            ));
        }
        Ok(())
    }
    /// What `match` asks, see `parser::IS_CASE`.
    fn case(&self, n: &str, args: &'a [Expr]) -> R<&'a str> {
        let t = self.expression(&args[0])?;
        let cases = args[1..].iter().filter_map(|x| match x {
            Expr::Lit(Value::String(s)) => Some(s.as_str()),
            _ => None,
        });
        let cases: Vec<_> = cases.collect();
        if n == parser::PART {
            let schema = self.schemas.get(t).copied().unwrap_or_default();
            let field = schema.iter().find(|f| *f.0 == *cases[0]);
            return Ok(field.map_or("", |f| &f.1));
        }
        let of = parser::case_of(cases[0]).map_or("", |x| x.0);
        for x in &cases {
            let own = parser::case_of(x).map_or("", |x| x.0);
            if own != of {
                return Err(format!("{} is a case of {own}, not of {of}", called(x)));
            }
        }
        fits(t, of)?;
        if n == parser::IS_CASE {
            return Ok("Bool");
        }
        let all = self.enums.get(of).into_iter().flatten();
        let missing = all.filter(|x| !cases.contains(*x)).map(|x| called(x));
        let missing: Vec<_> = missing.collect();
        match missing.is_empty() {
            true => Ok("Unit"),
            false => Err(format!("match leaves out {}", missing.join(", "))),
        }
    }
    fn call(&self, n: &'a Word, args: &'a [Expr]) -> R<&'a str> {
        let n = &*n.name;
        match n {
            parser::IS_CASE | parser::PART | parser::MISSED => return self.case(n, args),
            "window" | "window_test" => {
                let (config, events, key) = window_args(n, args)?;
                self.handler(key, "window", "event")?;
                fits(self.expression(config)?, "Dict")?;
                if let Some(e) = events {
                    fits(self.expression(e)?, "Array")?
                }
                return Ok("Dict");
            }
            "serve" | "serve_n" => {
                let (port, count, key) = server_args(n, args)?;
                self.handler(key, "HTTP", "req")?;
                fits(self.expression(port)?, "Int")?;
                if let Some(e) = count {
                    fits(self.expression(e)?, "Int")?
                }
                return Ok("Unit");
            }
            "parallel_map" => {
                let [a, b, Expr::Name(key)] = args else {
                    return Err("expected parallel_map(start, end, function)".into());
                };
                if !self.mappers.contains(&**key) {
                    return Err(
                        "parallel_map requires a pure arithmetic Int -> Int function".into(),
                    );
                }
                let (t, u) = (self.expression(a)?, self.expression(b)?);
                fits(t, "Int")?;
                fits(u, "Int")?;
                return Ok("Array<Int>");
            }
            "sum" | "mean"
                if !self.defs.contains_key(n)
                    && column_read(args)
                        .and_then(|(base, _)| self.var(base))
                        .is_some_and(|v| v.ty == "DataFrame") =>
            {
                return Ok("Float64");
            }
            _ => {}
        }
        self.sql_call(n, args);
        if matches!(n, "print" | "str" | "sequential") && !self.defs.contains_key(n) {
            for x in args {
                self.wants_result(x)?;
                if let Expr::Array(all) = x {
                    all.iter().try_for_each(|x| self.wants_result(x))?
                }
            }
        }
        let types = args.iter().map(|e| self.expression(e));
        let types = types.collect::<R<Vec<_>>>()?;
        let Some((inputs, result)) = self.defs.get(n) else {
            let ty = builtin(n, &types)?;
            if ty == secret::TYPE && self.has_type(ty) {
                return Err(format!(
                    "{n} gives a Secret, but the program has its own type with this name"
                ));
            }
            if let Some(count) = higher::gives(n)
                && let Some((f, least, most)) = args.last().and_then(|f| self.takes(f))
                && !(least..=most).contains(&count)
            {
                return Err(format!(
                    "{} expects {most} arguments, and {n} gives it {count}",
                    called(f)
                ));
            }
            if let Some(instead) = in_place_of(n) {
                self.once(format!(
                    "Matrix will go in a later version, write {instead} in place of {n}(...)"
                ))
            }
            // Not for f64, which says that a decimal is wanted from here on.
            if matches!((n, args), ("fixed", [_, digits]) if !matches!(digits, Expr::Lit(Value::Int(0))))
                || n == "sqrt"
            {
                self.keeps_fraction(&args[0])
            }
            return Ok(match n {
                "slice" => collection(types[0]).0,
                "filter" | "sort_by" | parser::PAIRS
                    if ty == "Array" && collection(types[0]).0 == "Array" =>
                {
                    types[0]
                }
                parser::PAIR_VALUE => collection(types[0]).1,
                "attempt" => "Dict",
                _ => ty,
            });
        };
        if args.len() != inputs.len() {
            return Err(format!("{} expects {} arguments", called(n), inputs.len()));
        }
        for ((e, t), wanted) in args.iter().zip(&types).zip(inputs) {
            self.elements(e, wanted)?;
            fits(t, wanted)?
        }
        if self.schemas.contains_key(n) {
            return Ok(parser::case_of(n).map_or(n, |x| x.0));
        }
        let found = match self.formulas.get(n) {
            Some(f) => result_type(f, &types).map_err(|e| format!("in {n}: {e}"))?,
            None => "",
        };
        Ok(
            if self.whole.contains(n) && types.iter().all(|t| *t == "Int") {
                "Int"
            } else if result.is_empty() {
                found
            } else {
                result
            },
        )
    }
    fn program(&mut self, b: &'a Block) -> R<()> {
        let mut failed: HashMap<usize, String> = HashMap::default();
        let mut functions = HashMap::default();
        for (i, (_, s)) in b.iter().enumerate() {
            let (Stmt::Struct(n, _) | Stmt::Def(n, _)) = s else {
                continue;
            };
            let is_struct = matches!(s, Stmt::Struct(..));
            let taken = if reserved(n) {
                Some(built_in(n))
            } else if self.defs.contains_key(&**n) {
                let kind = if is_struct { "struct" } else { "function" };
                Some(format!("duplicate {kind} '{n}'"))
            } else if is_struct && (built_in_type(n) || self.has_type(n)) {
                Some(format!("'{n}' is a built-in type, choose another name"))
            } else {
                None
            };
            if let Some(reason) = taken {
                failed.insert(i, reason);
                continue;
            }
            let signature = match s {
                Stmt::Def(_, f) => {
                    functions.insert(n.as_str(), i);
                    if !f.4.is_empty() {
                        self.least.insert(n, f.0.len() - f.4.len());
                    }
                    if ir::Plan::mapper(f).is_some() {
                        self.mappers.insert(n);
                    }
                    (f.0.iter().map(|p| p.1.as_str()).collect(), f.1.as_str())
                }
                Stmt::Struct(_, fields) => {
                    self.schemas.insert(n, fields);
                    if let Some((of, _)) = parser::case_of(n) {
                        self.enums.entry(of).or_default().push(n)
                    }
                    (fields.iter().map(|p| p.1.as_str()).collect(), n.as_str())
                }
                _ => unreachable!(),
            };
            self.defs.insert(n, signature);
        }
        // A name taken twice would only cause misleading errors elsewhere.
        if let Some(i) = failed.keys().min() {
            return Err(at_line(&b[*i].0, failed[i].clone()));
        }
        for (i, (_, s)) in b.iter().enumerate() {
            if let Stmt::Struct(_, fields) = s
                && let Some(e) = fields.iter().find_map(|(_, t)| self.valid(t).err())
            {
                failed.entry(i).or_insert(e);
            }
        }
        for i in self.callees_first(b, &functions) {
            if let Stmt::Def(n, f) = &b[i].1
                && let Err(e) = self.define(n, f)
            {
                failed.insert(i, e);
            }
        }
        self.scopes.push(HashMap::default());
        for (i, (line, s)) in b.iter().enumerate() {
            if let Some(e) = failed.remove(&i) {
                return Err(at_line(line, e));
            }
            if !matches!(s, Stmt::Struct(..) | Stmt::Def(..)) {
                self.line.set(*line);
                self.statement(s).map_err(|e| at_line(line, e))?
            }
        }
        self.scopes.pop();
        Ok(())
    }
    // Mappers go first: parallel_map names one without calling it, and they call nothing.
    // The explicit stack keeps a long chain of functions from exhausting the real one.
    fn callees_first(&self, block: &Block, functions: &HashMap<&str, usize>) -> Vec<usize> {
        let callees = |i: usize| {
            let mut found = vec![];
            if let Stmt::Def(_, f) = &block[i].1 {
                compiler::calls_where(&f.2, &mut |n| {
                    found.extend(functions.get(n));
                    false
                });
            }
            found.reverse();
            found
        };
        let mut roots: Vec<usize> = functions.values().copied().collect();
        roots.sort_unstable_by_key(|&i| {
            let mapper = matches!(&block[i].1, Stmt::Def(n, _) if self.mappers.contains(&**n));
            (!mapper, i)
        });
        let mut seen = HashSet::default();
        let mut order = vec![];
        for root in roots {
            if !seen.insert(root) {
                continue;
            }
            let mut stack = vec![(root, callees(root))];
            while let Some((i, rest)) = stack.last_mut() {
                if let Some(next) = rest.pop() {
                    if seen.insert(next) {
                        stack.push((next, callees(next)));
                    }
                } else {
                    order.push(*i);
                    stack.pop();
                }
            }
        }
        order
    }
    fn define(&mut self, n: &'a str, f: &'a Function) -> R<()> {
        let typed = !f.1.is_empty() && f.0.iter().all(|p| !p.1.is_empty());
        self.function(n, f, false)?;
        if !typed
            && matches!(f.1.as_str(), "" | "Int")
            && f.0.iter().all(|p| matches!(p.1.as_str(), "" | "Int"))
            && returns(&f.2)
            && (only_ints(n, &f.2) || self.mappers.contains(n))
        {
            let general = self.defs[n].clone();
            self.function(n, f, true)?;
            self.defs.insert(n, general);
            self.whole.insert(n);
        }
        if let [(_, Stmt::Return(e))] = f.2.as_slice()
            && formula(e)
            && !typed
        {
            self.formulas.insert(n, f);
        }
        Ok(())
    }
    /// The body of a function, for its own types or for whole numbers only.
    fn function(&mut self, n: &'a str, f: &'a Function, ints: bool) -> R<()> {
        let own = |t: &'a str| if ints { "Int" } else { t };
        let result = own(&f.1);
        self.valid(result)?;
        for ((k, t), x) in f.0.iter().rev().zip(f.4.iter().rev()) {
            let own = self.expression(x)?;
            fits(own, t).map_err(|e| format!("the value for '{k}': {e}"))?;
            self.elements(x, t)?
        }
        let inputs = f.0.iter().map(|p| own(&p.1)).collect();
        self.defs.insert(n, (inputs, result));
        let outer = std::mem::replace(&mut self.scopes, vec![HashMap::default()]);
        self.returns = Some(result);
        self.enter(Some((n, f)));
        let done = self.body(f, own);
        self.enter(None);
        self.scopes = outer;
        self.returns = None;
        done?;
        if !matches!(result, "" | "Unit") && !returns(&f.2) {
            return Err(format!(
                "{} may finish without returning {result}",
                called(n)
            ));
        }
        Ok(())
    }
    fn body(&mut self, f: &'a Function, own: impl Fn(&'a str) -> &'a str) -> R<()> {
        for (k, t) in &f.0 {
            let t = own(t);
            self.valid(t)?;
            self.declare(k, t, false)?;
        }
        let first = [&self.notes, &self.sql_notes].map(|all| all.borrow().len());
        self.block(&f.2).map_err(|e| f.annotate(e))?;
        for (all, first) in [&self.notes, &self.sql_notes].into_iter().zip(first) {
            for (_, note) in &mut all.borrow_mut()[first..] {
                *note = f.annotate(std::mem::take(note))
            }
        }
        Ok(())
    }
    fn block(&mut self, b: &'a Block) -> R<()> {
        for (line, s) in b {
            self.line.set(*line);
            self.statement(s).map_err(|e| at_line(line, e))?
        }
        Ok(())
    }
    /// A block with variables of its own, maybe the one of a loop.
    fn nested(&mut self, b: &'a Block, with: Option<(&'a str, &'a str, bool)>) -> R<()> {
        self.scopes.push(HashMap::default());
        if let Some((n, ty, open)) = with {
            self.declare(n, ty, false)?.open.set(open);
        }
        self.block(b)?;
        self.scopes.pop();
        Ok(())
    }
    fn statement(&mut self, s: &'a Stmt) -> R<()> {
        use Stmt::*;
        match s {
            Import(_) => return Err("unresolved import".into()),
            Struct(..) | Def(..) => unreachable!("definitions are top level"),
            Bind(n, mutable, ty, e) => {
                self.valid(ty)?;
                if !mutable && ty.is_empty() && !n.is_own() && self.var(n).is_some() {
                    return self.assign(n, e);
                }
                let t = self.expression(e)?;
                fits(t, ty)?;
                self.elements(e, ty)?;
                self.declare(n, if ty.is_empty() { t } else { ty }, *mutable)?;
                self.follow(self.var(n).expect("the new one"), e, true);
                let var = self.scopes.last_mut().and_then(|all| all.get_mut(&*n.name));
                let var = var.expect("the new one");
                if !mutable && let Expr::Array(items) = e {
                    let int = |e| matches!(e, &Expr::Lit(Value::Int(_)));
                    var.ints = !items.is_empty() && items.iter().all(int)
                }
            }
            Set(n, e) => self.assign(n, e)?,
            Break | Continue => (),
            Eval(e) => {
                self.wants_result(e)?;
                self.expression(e)?;
                self.unused(e)
            }
            Return(e) => {
                let target = self.returns.ok_or("return outside function")?;
                fits(self.expression(e)?, target)?;
                self.gives(e);
                self.elements(e, target)?
            }
            If(c, a, b) => {
                fits(self.expression(c)?, "Bool")?;
                self.nested(a, None)?;
                self.nested(b, None)?
            }
            While(_, c, b) => {
                fits(self.expression(c)?, "Bool")?;
                self.nested(b, None)?
            }
            Each(_, n, source, b) => {
                let item = if let Some(path) = source.csv_path()? {
                    fits(self.expression(path)?, "String")?;
                    "Array<String>"
                } else {
                    let t = self.expression(source)?;
                    fits(t, "Array")?;
                    collection(t).1
                };
                let open = self.open_items(source);
                self.nested(b, Some((n, item, open)))?
            }
            For(_, n, a, z, b) => {
                let (t, u) = (self.expression(a)?, self.expression(z)?);
                fits(t, "Int")?;
                fits(u, "Int")?;
                self.nested(b, Some((n, "Int", false)))?
            }
        }
        Ok(())
    }
    fn assign(&self, n: &str, e: &'a Expr) -> R<()> {
        let var = self.var(n).ok_or_else(|| format!("unknown variable {n}"))?;
        if !var.mutable {
            return Err(format!("'{n}' is immutable, declare with var"));
        }
        fits(self.expression(e)?, var.ty)?;
        self.follow(var, e, false);
        self.elements(e, var.ty)?;
        let elem = collection(var.ty).1;
        if !elem.is_empty()
            && let Some((_, args)) = e.update_of(n, var.ty)
            && let Some(x) = args.last()
        {
            fits(self.expression(x)?, elem)?
        }
        Ok(())
    }
}
pub const TYPES: [&str; 18] = [
    "String",
    "Int",
    "Unit",
    "ReadTask",
    "Database",
    "Array",
    "Dict",
    "Bool",
    "Float32",
    "Float64",
    "Matrix",
    "Tensor",
    "Model",
    "Layer",
    "DataFrame",
    "CsvScan",
    "Missing",
    "fn",
];
pub fn built_in_type(t: &str) -> bool {
    TYPES.contains(&t)
}
/// Whether Tai has a function with this name.
pub fn is_built_in(n: &str) -> bool {
    reserved(n)
        || text::signature(n).is_some()
        || lists::direct(n).is_some()
        || bits::direct(n).is_some()
        || chart::direct(n).is_some()
        || secret::direct(n).is_some()
        || separate::direct(n).is_some()
        || pictures::direct(n).is_some()
        || higher::gives(n).is_some()
        || files::signature(n).is_some()
        || process::signature(n).is_some()
        || frame::signature(n).is_some()
        || stats::signature(n).is_some()
        || nn::signature(n, 0).is_some()
        || math::TRAINING.contains(&n)
        || metal::FUNCTIONS.contains(&n)
}
/// Why a built-in function cannot be a value.
pub fn only_called(n: &str) -> Option<String> {
    let odd = parser::looks_at_arguments(n)
        // So that no statement for a database gets past `sql`.
        || n.starts_with("db_")
        // Its options have names.
        || n == "train";
    odd.then(|| format!("{n} is no value, write a function that calls it, e.g. fn(x) = {n}(x)"))
}
pub fn built_in(n: &str) -> String {
    format!("'{n}' is a built-in function, choose another name")
}
/// Built-in names a program may not give to its own functions and structs. For every other
/// built-in the program's own function wins, so new built-ins never break old programs.
/// The list is part of the promise of Tai 1 and may only shrink: tests/contract/reserved.txt.
pub fn reserved(n: &str) -> bool {
    matches!(
        n,
        "csv_rows" | "parallel_map" | "serve" | "serve_n" | "window" | "window_test"
    ) || sqlite::signature(n).is_some()
        || html::known(n)
        || data::signature(n).is_some()
        || math::BUILTINS.contains(&n)
        || matches!(n, "len" | "put" | "push" | "set_at" | "has" | "print")
}
fn returns(b: &Block) -> bool {
    b.iter().any(|(_, s)| match s {
        Stmt::Return(_) => true,
        Stmt::Eval(Expr::Call(n, _)) => n == parser::MISSED,
        // What `match` becomes.
        Stmt::If(Expr::Lit(Value::Bool(true)), a, _) => returns(a),
        Stmt::If(_, a, b) => returns(a) && returns(b),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::reserved;
    use std::{collections::BTreeSet, fs};
    // Tai 1 promises that a name programs may use today stays theirs, so the list may only
    // shrink. A new built-in goes into the group where the program's own function wins.
    #[test]
    fn reserved_names_never_grow() {
        let mut found = BTreeSet::new();
        for file in fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_some_and(|x| x == "rs") {
                let source = fs::read_to_string(path).unwrap();
                let names = source.split('"').filter(|n| reserved(n));
                found.extend(names.map(str::to_owned));
            }
        }
        let listed = include_str!("../tests/contract/reserved.txt").lines();
        assert_eq!(found, listed.map(str::to_owned).collect::<BTreeSet<_>>());
    }
}
