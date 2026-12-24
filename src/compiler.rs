use super::*;
use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    process::{Command, Stdio},
};

// Identifiers become numeric slots. Only escaped literals and parser operators
// cross the source boundary. Unknown types retain runtime checks.
#[derive(Default)]
struct Lower {
    full_runtime: Cell<bool>,
    uses_frame: Cell<bool>,
    uses_stats: Cell<bool>,
    uses_text: Cell<bool>,
    uses_files: Cell<bool>,
    uses_process: Cell<bool>,
    int_variants: HashMap<String, usize>,
    formulas: HashMap<String, Function>,
    scalar: Option<usize>,
    mappers: std::collections::HashSet<String>,
    uses_sqlite: Cell<bool>,
    uses_html: Cell<bool>,
    uses_ui: Cell<bool>,
    uses_web: Cell<bool>,
    uses_data: Cell<bool>,
    uses_args: Cell<bool>,
    scopes: Vec<HashMap<String, (usize, String, bool)>>,
    packed: std::collections::HashSet<usize>,
    next: usize,
    defs: HashMap<String, (usize, Vec<String>, String)>,
    // Number loops write calls of these out in place.
    bodies: ir::Functions,
    schemas: HashMap<String, Vec<(Rc<str>, String)>>,
    functions: String,
    returns: Option<String>,
}
// Only these functions can report exactly the three scalar errors below.
// Retain the ordinary entry point for callers that need String diagnostics.
fn scalar_body(name: &str, block: &Block) -> bool {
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
            int(name, a) && int(name, b) && scalar_body(name, yes) && scalar_body(name, no)
        }
        _ => false,
    })
}
// Infer a formula separately at each call. No external bindings or calls
// are permitted in a formula, so inference never expands a recursive graph.
fn formula(e: &Expr) -> bool {
    match e {
        Expr::Lit(_) | Expr::Name(_) => true,
        Expr::Binary(_, a, b) => formula(a) && formula(b),
        Expr::Not(x) => formula(x),
        _ => false,
    }
}
fn result_type(f: &Function, types: &[String]) -> R<String> {
    let mut local = Lower::default();
    local.scopes.push(HashMap::new());
    for ((name, ty), actual) in f.0.iter().zip(types) {
        local.declare(name, if ty.is_empty() { actual } else { ty }, false)?;
    }
    let Stmt::Return(e) = &f.2[0].1 else {
        unreachable!()
    };
    let (_, t) = local.expression(e)?;
    fits(&t, &f.1)?;
    Ok(t)
}
fn fits(t: &str, expected: &str) -> R<()> {
    if t.is_empty()
        || expected.is_empty()
        || t == expected
        || (collection(t).0 == collection(expected).0
            && (!t.contains('<') || !expected.contains('<')))
        || (expected == "number" && matches!(t, "Int" | "Float32" | "Float64"))
    {
        Ok(())
    } else {
        Err(format!("expected {expected}, got {t}"))
    }
}
// Cancel the outer constructor only for whole expressions emitted by this backend.
// Dynamic values still require a checked extraction.
fn integer(expr: &str) -> String {
    if let Some(inner) = expr
        .strip_prefix("Value::Int(")
        .and_then(|v| v.strip_suffix(')'))
    {
        format!("({inner})")
    } else {
        format!("({expr}).int()?")
    }
}
fn checked(code: &str, t: &str) -> String {
    if t.is_empty() {
        code.to_owned()
    } else {
        format!("typed({code},{t:?})?")
    }
}
fn builtin(n: &str, args: &[String]) -> R<String> {
    let (signature, result): (&[&str], &str) =
        if n == "predict" && args.first().is_some_and(|a| a == "Model" || a.is_empty()) {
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
            .or_else(|| files::signature(n))
            .or_else(|| process::signature(n))
            .or_else(|| frame::signature(n))
        {
            sig
        } else {
            match n {
                "print" => return Ok("Unit".into()),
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
                "matmul" if args.iter().any(|t| t == "Tensor") => (&["Tensor", "Tensor"], "Tensor"),
                "matmul" if args.iter().all(String::is_empty) => (&["", ""], ""),
                "matmul" => (&["Matrix", "Matrix"], "Matrix"),
                "dot" => (&["Array", "Array"], "Float64"),
                "vadd" => (&["Array", "Array"], "Array"),
                "sum" => (&[""], "Float64"),
                "seed" => (&["Int"], "Unit"),
                "clock_ms" | "random" => (&[], "Float64"),
                "pow" => (&["number", "number"], "Float64"),
                "f32" => (&["number"], "Float32"),
                _ if math::BUILTINS.contains(&n) => (&["number"], "Float64"),
                _ => return Err(format!("unknown function '{n}'")),
            }
        };
    if args.len() != signature.len() {
        return Err(format!("{n} expects {} arguments", signature.len()));
    }
    if let Some(e) = args.first().and_then(|t| text::misuse(n, t)) {
        return Err(e);
    }
    let scan = args.first().is_some_and(|a| a == "CsvScan");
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
    if deferred && scan {
        return Ok("CsvScan".into());
    }
    if deferred && args[0].is_empty() {
        return Ok(String::new());
    }
    Ok(result.into())
}
impl Lower {
    fn var(&self, n: &str) -> Option<&(usize, String, bool)> {
        self.scopes.iter().rev().find_map(|s| s.get(n))
    }
    fn declare(&mut self, n: &str, t: &str, m: bool) -> R<usize> {
        self.next += 1;
        if self
            .scopes
            .last_mut()
            .unwrap()
            .insert(n.into(), (self.next, t.into(), m))
            .is_some()
        {
            return Err(format!("duplicate variable '{n}'"));
        }
        Ok(self.next)
    }
    fn valid(&self, t: &str) -> R<()> {
        if t.contains('<') {
            return self.valid(collection(t).1);
        }
        if t.is_empty() || built_in_type(t) || self.schemas.contains_key(t) {
            Ok(())
        } else {
            Err(format!("unknown type {t}"))
        }
    }
    fn validate_literal(&self, e: &Expr, expected: &str) -> R<()> {
        let elem = collection(expected).1;
        if !elem.is_empty() {
            match e {
                Expr::Array(xs) => {
                    for x in xs {
                        fits(&self.expression(x)?.1, elem)?
                    }
                }
                Expr::Dict(xs) => {
                    for (_, x) in xs {
                        fits(&self.expression(x)?.1, elem)?
                    }
                }
                _ => (),
            }
        }
        Ok(())
    }
    fn expression(&self, e: &Expr) -> R<(String, String)> {
        use Expr::*;
        // Default to the complete runtime for any new expression or builtin.
        match e {
            Lit(_) | Name(_) | Not(_) | Binary(..) => (),
            Call(n, _) if n == "print" || self.defs.contains_key(&**n) => (),
            _ => self.full_runtime.set(true),
        }
        let pair = |c: String, t: &str| Ok((c, t.to_owned()));
        match e {
            Lit(v) => pair(
                match v {
                    Value::Int(i) => format!("Value::Int({i}i64)"),
                    Value::Bool(b) => format!("Value::Bool({b})"),
                    Value::F64(x) => format!("Value::F64(f64::from_bits({}))", x.to_bits()),
                    Value::String(s) => format!("constant!({s:?})"),
                    _ => unreachable!(),
                },
                v.ty(),
            ),
            Name(n) => {
                let (i, t, _) = self
                    .var(n)
                    .ok_or_else(|| format!("unknown variable '{n}'"))?;
                if t == "Int" {
                    return pair(format!("Value::Int(v{i})"), t);
                }
                if self.packed.contains(i) {
                    return pair(format!("Value::Array(v{i}.clone())"), t);
                }
                pair(format!("v{i}.clone()"), t)
            }
            Not(e) => {
                let (x, t) = self.expression(e)?;
                fits(&t, "Bool")?;
                pair(format!("Value::Bool(!boolean({x})?)"), "Bool")
            }
            Array(items) => {
                let parts = items
                    .iter()
                    .map(|x| self.expression(x).map(|p| p.0))
                    .collect::<R<Vec<_>>>()?;
                pair(
                    format!("Value::Array(Rc::new(vec![{}].into()))", parts.join(",")),
                    "Array",
                )
            }
            Dict(items) => {
                let mut parts = vec![];
                let mut seen = std::collections::HashSet::new();
                for (k, v) in items {
                    if !seen.insert(k) {
                        return Err(format!("duplicate key {k}"));
                    }
                    parts.push(format!("({k:?}.into(),{})", self.expression(v)?.0))
                }
                pair(
                    format!(
                        "Value::Dict(Rc::new(Fields::from([{}])))",
                        parts.join(",")
                    ),
                    "Dict",
                )
            }
            Field(a, k) => {
                let (x, t) = self.expression(a)?;
                if t.is_empty() || t == "DataFrame" || collection(&t).0 == "Dict" {
                    let ty = collection(&t).1;
                    return pair(format!("field({},{k:?})?", borrowed(a, &x)), ty);
                }
                let schema = self.schemas.get(&t);
                let (_, ty) = schema
                    .and_then(|s| s.iter().find(|(n, _)| **n == **k))
                    .ok_or_else(|| format!("{t} has no field {k}"))?;
                let before = |x: &&(Rc<str>, String)| *x.0 < **k;
                let place = schema.into_iter().flatten().filter(before).count();
                pair(format!("{}.nth({place}).clone()", part_of(a, &x)), ty)
            }
            Index(a, i) => {
                let (x, t) = self.expression(a)?;
                let (y, u) = self.expression(i)?;
                if let Name(n) = &**a
                    && let Some((id, _, _)) = self.var(n)
                    && self.packed.contains(id)
                {
                    fits(&u, "Int")?;
                    let y = integer(&y);
                    return pair(format!("Value::Int(v{id}.int_at(({y}) as usize)?)"), "Int");
                }
                match collection(&t).0 {
                    "Array" | "String" => fits(&u, "Int")?,
                    "" => (),
                    "Dict" | "DataFrame" => fits(&u, "String")?,
                    _ if self.schemas.contains_key(&t) => fits(&u, "String")?,
                    _ => return Err(format!("cannot index {t}")),
                }
                pair(
                    format!("index({},{})?", borrowed(a, &x), borrowed(i, &y)),
                    if t == "String" {
                        "String"
                    } else {
                        collection(&t).1
                    },
                )
            }
            Binary(op, a, b) => {
                let (x, t) = self.expression(a)?;
                let (y, u) = self.expression(b)?;
                let logic = matches!(op, Operator::And | Operator::Or);
                let cmp = matches!(op, Operator::Test(_));
                let op = op.text();
                if logic {
                    fits(&t, "Bool")?;
                    fits(&u, "Bool")?;
                    return pair(
                        format!("Value::Bool(boolean({x})? {op} boolean({y})?)"),
                        "Bool",
                    );
                }
                if t == "Int" && u == "Int" {
                    let (x, y) = (integer(&x), integer(&y));
                    if cmp && self.scalar.is_some() {
                        return pair(format!("({x} {op} {y})"), "Bool");
                    }
                    if cmp {
                        return pair(format!("Value::Bool({x} {op} {y})"), "Bool");
                    }
                    if matches!(op, "/" | "%") {
                        let method = if op == "/" {
                            "checked_div"
                        } else {
                            "checked_rem"
                        };
                        return pair(
                            format!(
                                "Value::Int({{let lhs={x};let rhs={y};if rhs==0{{return Err(ScalarError::Zero.into())}}lhs.{method}(rhs).ok_or(ScalarError::Overflow)?}})"
                            ),
                            "Int",
                        );
                    }
                    let method = match op {
                        "+" => "checked_add",
                        "-" => "checked_sub",
                        "*" => "checked_mul",
                        "/" => "checked_div",
                        "%" => "checked_rem",
                        _ => unreachable!(),
                    };
                    return pair(
                        format!("Value::Int(({x}).{method}({y}).ok_or(ScalarError::Overflow)?)"),
                        "Int",
                    );
                }
                self.full_runtime.set(true);
                let ty = if matches!(op, "==" | "!=") {
                    "Bool"
                } else if t == "Tensor" || u == "Tensor" {
                    if !matches!(op, "+" | "-" | "*" | "/") {
                        return Err("invalid tensor operator".into());
                    }
                    if t != "Tensor" {
                        fits(&t, "number")?
                    }
                    if u != "Tensor" {
                        fits(&u, "number")?
                    }
                    "Tensor"
                } else if t.is_empty() || u.is_empty() {
                    if cmp { "Bool" } else { "" }
                } else if op == "+" && t == "String" && u == t {
                    "String"
                } else {
                    // As at run time, joining text needs text on both sides.
                    let wanted = if op == "+" && (t == "String" || u == "String") {
                        "String"
                    } else {
                        "number"
                    };
                    if !matches!(op, "==" | "!=") {
                        fits(&t, wanted)?;
                        fits(&u, wanted)?;
                    }
                    if cmp {
                        "Bool"
                    } else if t == "Float64" || u == "Float64" {
                        "Float64"
                    } else {
                        "Float32"
                    }
                };
                pair(format!("combined({x},{op:?},{y})?"), ty)
            }
            Call(n, args) => {
                let n = &*n.name;
                if matches!(n, "window" | "window_test") {
                    let (config, script, key) = window_args(n, args)?;
                    let (id, sig, ret) = self.defs.get(key).ok_or("unknown window handler")?;
                    if self.schemas.contains_key(key) || sig != &["Dict"] || ret != "Dict" {
                        return Err("window handler must be fn handler(event: Dict) -> Dict".into());
                    }
                    self.uses_ui.set(true);
                    self.uses_data.set(true);
                    // The browser window backend reuses the HTTP reader in web.rs.
                    self.uses_web.set(true);
                    let (cfg, t) = self.expression(config)?;
                    fits(&t, "Dict")?;
                    let events = if let Some(e) = script {
                        let (x, t) = self.expression(e)?;
                        fits(&t, "Array")?;
                        format!("Some({x})")
                    } else {
                        "None".into()
                    };
                    return pair(
                        format!("ui::run({cfg}, {events}, |event|f{id}(vm,depth+1,event))?"),
                        "Dict",
                    );
                }
                if matches!(n, "serve" | "serve_n") {
                    let (port, count, key) = server_args(n, args)?;
                    let (id, sig, ret) = self.defs.get(key).ok_or("unknown HTTP handler")?;
                    if self.schemas.contains_key(key) || sig != &["Dict"] || ret != "Dict" {
                        return Err("HTTP handler must be fn handler(req: Dict) -> Dict".into());
                    }
                    self.uses_web.set(true);
                    self.uses_data.set(true);
                    let (p, t) = self.expression(port)?;
                    fits(&t, "Int")?;
                    let count = if let Some(e) = count {
                        let (x, t) = self.expression(e)?;
                        fits(&t, "Int")?;
                        format!("Some({})", integer(&x))
                    } else {
                        "None".into()
                    };
                    return pair(
                        format!(
                            "web::serve({}, {count},|req|f{id}(vm,depth+1,req))?",
                            integer(&p)
                        ),
                        "Unit",
                    );
                }
                if n == "parallel_map" {
                    let [a, b, Name(key)] = args.as_slice() else {
                        return Err("expected parallel_map(start, end, function)".into());
                    };
                    let key = &*key.name;
                    if !self.mappers.contains(key) {
                        return Err(
                            "parallel_map requires a pure arithmetic Int -> Int function".into(),
                        );
                    }
                    let id = self
                        .int_variants
                        .get(key)
                        .copied()
                        .unwrap_or(self.defs[key].0);
                    let (x, t) = self.expression(a)?;
                    let (y, u) = self.expression(b)?;
                    fits(&t, "Int")?;
                    fits(&u, "Int")?;
                    return pair(
                        format!(
                            "parallel::map({}, {},vm.workers,||{{let mut local=Vm::default();move|i|f{id}(&mut local,1,i)}})?",
                            integer(&x),
                            integer(&y)
                        ),
                        "Array<Int>",
                    );
                }
                if n == "len"
                    && let [Name(key)] = args.as_slice()
                    && let Some((id, _, _)) = self.var(key)
                    && self.packed.contains(id)
                {
                    return pair(format!("Value::Int(v{id}.len() as i64)"), "Int");
                }
                if matches!(n, "sum" | "mean")
                    && !self.defs.contains_key(n)
                    && let Some((base, key)) = column_read(args)
                    && let Some((id, ty, _)) = self.var(base)
                    && ty == "DataFrame"
                {
                    let call = if n == "sum" {
                        format!("df.sum_column({key:?})?")
                    } else {
                        self.uses_stats.set(true);
                        format!("stats::mean_column(df,{key:?})?")
                    };
                    return pair(
                        format!(
                            "{{let Value::Frame(df)=&v{id} else {{return Err(\"expected DataFrame\".into())}};{call}}}"
                        ),
                        "Float64",
                    );
                }
                let (mut parts, types): (Vec<_>, Vec<_>) = args
                    .iter()
                    .map(|e| self.expression(e))
                    .collect::<R<Vec<_>>>()?
                    .into_iter()
                    .unzip();
                if let Some((id, sig, ret)) = self.defs.get(n) {
                    if parts.len() != sig.len() {
                        return Err(format!("{n} expects {} arguments", sig.len()));
                    }
                    let mut unsure = vec![];
                    for (((x, t), u), a) in parts.iter_mut().zip(&types).zip(sig).zip(args) {
                        self.validate_literal(a, u)?;
                        fits(t, u)?;
                        unsure.push(t.is_empty() || u.contains('<'));
                        if unsure.last() == Some(&true) && !self.schemas.contains_key(n) {
                            *x = checked(x, u)
                        }
                    }
                    if let Some(schema) = self.schemas.get(n) {
                        // All parts are there before the first one is checked.
                        let mut code = String::new();
                        for (i, x) in parts.iter().enumerate() {
                            code += &format!("let a{i}={x};")
                        }
                        for (i, u) in sig.iter().enumerate().filter(|(i, _)| unsure[*i]) {
                            code += &format!("let a{i}={};", checked(&format!("a{i}"), u))
                        }
                        let mut order: Vec<_> = (0..parts.len()).collect();
                        order.sort_by_key(|&i| &schema[i].0);
                        let all: Vec<_> = order.iter().map(|i| format!("a{i}")).collect();
                        let all = all.join(",");
                        let new = format!("{{{code}Value::Struct(Struct::new(&S{id},[{all}]))}}");
                        return pair(new, n);
                    }
                    let inferred = if let Some(f) = self.formulas.get(n) {
                        result_type(f, &types).map_err(|e| format!("in {n}: {e}"))?
                    } else {
                        String::new()
                    };
                    let specialized = self
                        .int_variants
                        .get(n)
                        .filter(|_| types.iter().all(|t| t == "Int"));
                    let id = specialized.unwrap_or(id);
                    for (v, t) in parts.iter_mut().zip(sig) {
                        if specialized.is_some() || t == "Int" {
                            *v = integer(v)
                        }
                    }
                    let stmts = parts
                        .iter()
                        .enumerate()
                        .map(|(i, x)| format!("let a{i}={x};"))
                        .collect::<String>();
                    let params = (0..parts.len())
                        .map(|i| format!(",a{i}"))
                        .collect::<String>();
                    let call = if self.scalar == Some(*id) {
                        format!("{{{stmts} scalar{id}(depth+1{params})?}}")
                    } else {
                        format!("{{{stmts} f{id}(vm,depth+1{params})?}}")
                    };
                    if specialized.is_some() || ret == "Int" {
                        pair(format!("Value::Int({call})"), "Int")
                    } else if ret.is_empty() {
                        pair(call, &inferred)
                    } else {
                        pair(call, ret)
                    }
                } else {
                    let module = [
                        ("text", text::signature(n).is_some(), &self.uses_text),
                        ("files", files::signature(n).is_some(), &self.uses_files),
                        (
                            "process",
                            process::signature(n).is_some(),
                            &self.uses_process,
                        ),
                    ]
                    .into_iter()
                    .find(|m| m.1);
                    let ty = builtin(n, &types)?;
                    if let Some((module, _, used)) = module {
                        used.set(true);
                        // The element type is checked again wherever one is required.
                        let ty = if n == "slice" {
                            collection(&types[0]).0
                        } else {
                            &ty
                        };
                        let inputs = parts.join(",");
                        let code = if text::direct(n).is_some() {
                            format!("text::{n}(&[{inputs}])?")
                        } else {
                            format!("{{let inputs=[{inputs}];{module}::call({n:?},&inputs)?}}")
                        };
                        return pair(code, ty);
                    }
                    if nn::signature(n, parts.len()).is_some()
                        || (n == "predict" && types[0] == "Model")
                    {
                        return pair(
                            format!(
                                "{{let inputs=[{}]; nn::call({n:?},&inputs,vm)?}}",
                                parts.join(",")
                            ),
                            &ty,
                        );
                    }
                    if n == "predict" && types[0].is_empty() {
                        self.uses_stats.set(true);
                        return pair(
                            format!(
                                "{{let inputs=[{}]; if matches!(inputs[0],Value::Model(_)){{nn::call({n:?},&inputs,vm)?}}else{{stats::call({n:?},&inputs)?}}}}",
                                parts.join(",")
                            ),
                            &ty,
                        );
                    }
                    if sqlite::signature(n).is_some() {
                        self.uses_sqlite.set(true);
                        return pair(
                            format!(
                                "{{let inputs=[{}]; sqlite::call({n:?},&inputs)?}}",
                                parts.join(",")
                            ),
                            &ty,
                        );
                    }
                    if html::known(n) {
                        self.uses_html.set(true);
                        return pair(
                            format!(
                                "{{let inputs=[{}]; html::call({n:?},&inputs)?}}",
                                parts.join(",")
                            ),
                            &ty,
                        );
                    }
                    if frame::signature(n).is_some() {
                        self.uses_frame.set(true);
                        self.uses_data.set(true);
                        return pair(
                            format!(
                                "{{let inputs=[{}];frame::call({n:?},&inputs,vm.workers)?}}",
                                parts.join(",")
                            ),
                            &ty,
                        );
                    }
                    if stats::signature(n).is_some() {
                        self.uses_stats.set(true);
                        return pair(
                            format!(
                                "{{let inputs=[{}];stats::call({n:?},&inputs)?}}",
                                parts.join(",")
                            ),
                            &ty,
                        );
                    }
                    if data::signature(n).is_some() {
                        self.uses_data.set(true)
                    }
                    if n == "args" {
                        self.uses_args.set(true)
                    }
                    if n == "attempt" {
                        return pair(
                            format!("data::result((||->R<Value>{{Ok({})}})())", parts[0]),
                            "Dict",
                        );
                    }
                    if data::signature(n).is_some() {
                        let inputs = parts.join(",");
                        let code = if data::direct(n).is_some() {
                            format!("data::{n}(&[{inputs}])?")
                        } else {
                            format!("{{let inputs=[{inputs}];data::call({n:?},&inputs,&vm.args)?}}")
                        };
                        return pair(code, &ty);
                    }
                    let all = parts.join(",");
                    let direct = match n {
                        "print" => Some(format!("print(&[{all}])?")),
                        "put" | "push" | "set_at" => Some(format!("changed({n:?},&[{all}])?")),
                        "len" => {
                            let x = borrowed(&args[0], &parts[0]);
                            Some(format!("Value::Int(count({x})?)"))
                        }
                        "has" => {
                            let [x, key] = [0, 1].map(|i| borrowed(&args[i], &parts[i]));
                            Some(format!("Value::Bool(holds({x},{key})?)"))
                        }
                        _ => None,
                    };
                    if let Some(code) = direct {
                        return pair(code, &ty);
                    }
                    pair(
                        format!(
                            "{{let args:Vec<Value>=vec![{all}];vm.standard({n:?},&args)?}}"
                        ),
                        &ty,
                    )
                }
            }
        }
    }
    // As in the interpreter, definitions come before every other statement. Bodies are
    // compiled callees first, because a caller infers more from a function already seen.
    // The first mistake in source order is still the one reported.
    fn program(&mut self, b: &Block) -> R<String> {
        let mut failed: HashMap<usize, String> = HashMap::new();
        let mut functions = HashMap::new();
        for (i, (_, s)) in b.iter().enumerate() {
            let (Stmt::Struct(n, _) | Stmt::Def(n, _)) = s else {
                continue;
            };
            let is_struct = matches!(s, Stmt::Struct(..));
            let taken = if reserved(n) {
                Some(built_in(n))
            } else if self.defs.contains_key(n) {
                let kind = if is_struct { "struct" } else { "function" };
                Some(format!("duplicate {kind} '{n}'"))
            } else if is_struct && self.valid(n).is_ok() {
                Some(format!("'{n}' is a built-in type, choose another name"))
            } else {
                None
            };
            if let Some(reason) = taken {
                failed.insert(i, reason);
                continue;
            }
            let params = match s {
                Stmt::Struct(_, fields) => {
                    self.schemas.insert(n.clone(), fields.clone());
                    self.full_runtime.set(true);
                    let mut names: Vec<_> = fields.iter().map(|f| &f.0).collect();
                    names.sort_unstable();
                    let id = i * 2 + 1;
                    self.functions +=
                        &format!("static S{id}:Shape=Shape{{name:{n:?},fields:&{names:?}}};\n");
                    fields.iter().map(|p| p.1.clone()).collect()
                }
                Stmt::Def(_, f) => {
                    functions.insert(n.as_str(), i);
                    self.bodies.insert(n.clone(), Rc::new(f.clone()));
                    if ir::Plan::mapper(f).is_some() {
                        self.mappers.insert(n.clone());
                    }
                    f.0.iter().map(|p| p.1.clone()).collect()
                }
                _ => unreachable!(),
            };
            let result = if let Stmt::Def(_, f) = s { &f.1 } else { n };
            self.defs
                .insert(n.clone(), (i * 2 + 1, params, result.clone()));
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
        for i in callees_first(b, &functions) {
            if let Stmt::Def(n, f) = &b[i].1
                && let Err(e) = self.define(n, f, i * 2 + 1)
            {
                failed.insert(i, e);
            }
        }
        self.scopes.push(HashMap::new());
        let mut out = String::new();
        for (i, (line, s)) in b.iter().enumerate() {
            if let Some(e) = failed.remove(&i) {
                return Err(at_line(line, e));
            }
            if !matches!(s, Stmt::Struct(..) | Stmt::Def(..)) {
                out.push_str(&self.statement(s).map_err(|e| at_line(line, e))?);
                out.push('\n')
            }
        }
        self.scopes.pop();
        Ok(out)
    }
    fn define(&mut self, n: &str, f: &Function, id: usize) -> R<()> {
        let typed = !f.1.is_empty() && f.0.iter().all(|p| !p.1.is_empty());
        if !typed {
            self.full_runtime.set(true)
        }
        self.emit_function(n, f, id)?;
        if !typed
            && matches!(f.1.as_str(), "" | "Int")
            && f.0.iter().all(|p| matches!(p.1.as_str(), "" | "Int"))
            && returns(&f.2)
            && (scalar_body(n, &f.2) || self.mappers.contains(n))
        {
            let mut ints = f.clone();
            for (_, ty) in &mut ints.0 {
                *ty = "Int".into()
            }
            ints.1 = "Int".into();
            let general = self.defs[n].clone();
            self.emit_function(n, &ints, id + 1)?;
            self.defs.insert(n.into(), general);
            self.int_variants.insert(n.into(), id + 1);
        }
        if let [(_, Stmt::Return(e))] = f.2.as_slice()
            && formula(e)
            && !typed
        {
            self.formulas.insert(n.into(), f.clone());
        }
        Ok(())
    }
    fn block(&mut self, b: &Block) -> R<String> {
        let mut out = String::new();
        for (line, s) in b {
            let part = self.statement(s).map_err(|e| at_line(line, e))?;
            out.push_str(&part);
            out.push('\n')
        }
        Ok(out)
    }
    fn nested(&mut self, b: &Block) -> R<String> {
        self.scopes.push(HashMap::new());
        let code = self.block(b)?;
        self.scopes.pop();
        Ok(code)
    }
    fn condition(&self, e: &Expr) -> R<String> {
        let (x, t) = self.expression(e)?;
        fits(&t, "Bool")?;
        if self.scalar.is_some() {
            return Ok(x);
        }
        Ok(format!("boolean({x})?"))
    }
    fn emit_function(&mut self, n: &str, f: &Function, id: usize) -> R<()> {
        self.valid(&f.1)?;

        self.defs.insert(
            n.to_owned(),
            (id, f.0.iter().map(|a| a.1.clone()).collect(), f.1.clone()),
        );
        let outer = std::mem::replace(&mut self.scopes, vec![HashMap::new()]);
        let mut params = String::new();
        let mut inputs = String::new();
        for (k, t) in &f.0 {
            self.valid(t)?;
            let slot = self.declare(k, t, false)?;
            let kind = if t == "Int" { "i64" } else { "Value" };
            inputs.push_str(&format!(",v{slot}"));
            params.push_str(&format!(",v{slot}:{kind}"))
        }
        self.returns = Some(f.1.clone());
        let scalar = f.1 == "Int" && f.0.iter().all(|p| p.1 == "Int") && scalar_body(n, &f.2);
        self.scalar = scalar.then_some(id);
        let code = self.block(&f.2).map_err(|e| f.annotate(e));
        self.scalar = None;
        self.scopes = outer;
        self.returns = None;
        let code = code?;
        if !matches!(f.1.as_str(), "" | "Unit") && !returns(&f.2) {
            return Err(format!("{n} may finish without returning {}", f.1));
        }
        let (kind, tail) = if f.1 == "Int" {
            ("i64", "unreachable!()")
        } else {
            ("Value", "Ok(Value::Unit)")
        };
        if scalar {
            self.functions.push_str(&format!("fn f{id}(_vm:&mut Vm,depth:usize{params})->R<i64>{{scalar{id}(depth{inputs}).map_err(String::from)}}\nfn scalar{id}(depth:usize{params})->Result<i64,ScalarError>{{if depth>128{{return Err(ScalarError::Depth)}} {code} {tail}}}\n"));
            return Ok(());
        }
        self.functions.push_str(&format!("fn f{id}(vm:&mut Vm,depth:usize{params})->R<{kind}>{{if depth>128{{return Err(\"call depth exceeded\".into())}} {code} {tail}}}\n"));
        Ok(())
    }
    fn statement(&mut self, s: &Stmt) -> R<String> {
        use Stmt::*;
        match s {
            Bind(..) | Set(..) | Return(_) | Eval(_) | If(..) | While(..) | For(..) | Break
            | Continue => (),
            _ => self.full_runtime.set(true),
        }
        match s {
            Import(_) => Err("unresolved import".into()),
            Struct(..) | Def(..) => unreachable!("definitions are top level"),
            Bind(n, mutable, ty, e) => {
                self.valid(ty)?;
                if !mutable && ty.is_empty() && self.var(n).is_some() {
                    return self.assign(n, e);
                }
                let (mut x, t) = self.expression(e)?;
                fits(&t, ty)?;
                self.validate_literal(e, ty)?;
                if t.is_empty() || ty.contains('<') {
                    x = checked(&x, ty)
                }
                let slot = self.declare(n, if ty.is_empty() { &t } else { ty }, *mutable)?;
                if t == "Int" || ty == "Int" {
                    x = integer(&x)
                }
                if !mutable
                    && let Expr::Array(items) = e
                    && !items.is_empty()
                    && items.iter().all(|e| matches!(e, Expr::Lit(Value::Int(_))))
                {
                    let nums = items
                        .iter()
                        .map(|e| match e {
                            Expr::Lit(Value::Int(i)) => format!("{i}i64"),
                            _ => unreachable!(),
                        })
                        .collect::<Vec<_>>()
                        .join(",");
                    self.packed.insert(slot);
                    x = format!("Rc::new(Buffer::Int(vec![{nums}]))");
                }
                Ok(format!(
                    "let {}v{slot}={x};",
                    if *mutable { "mut " } else { "" }
                ))
            }
            Set(n, e) => self.assign(n, e),
            Break => Ok("break;".into()),
            Continue => Ok("continue;".into()),
            Eval(e) => Ok(format!("let _={};", self.expression(e)?.0)),
            Return(e) => {
                let target = self.returns.as_ref().ok_or("return outside function")?;
                let (mut x, t) = self.expression(e)?;
                fits(&t, target)?;
                self.validate_literal(e, target)?;
                if t.is_empty() || target.contains('<') {
                    x = checked(&x, target)
                }
                if target == "Int" {
                    x = integer(&x)
                }
                Ok(format!("return Ok({x});"))
            }
            If(c, a, b) => Ok(format!(
                "if {}{{{}}}else{{{}}}",
                self.condition(c)?,
                self.nested(a)?,
                self.nested(b)?
            )),
            While(_, c, b) => {
                let before = self.parts().map(Cell::get);
                let slow = format!("while {}{{{}}}", self.condition(c)?, self.nested(b)?);
                Ok(self.numbers("", loops::Through::While(c), b, slow, before))
            }
            Each(_, n, source, b) => {
                let (expr, item, stream) = if let Some(path) = source.csv_path()? {
                    let (x, t) = self.expression(path)?;
                    fits(&t, "String")?;
                    self.uses_data.set(true);
                    (x, "Array<String>".to_string(), true)
                } else {
                    let (x, t) = self.expression(source)?;
                    fits(&t, "Array")?;
                    (x, collection(&t).1.to_owned(), false)
                };
                let before = self.parts().map(Cell::get);
                self.scopes.push(HashMap::new());
                let id = self.declare(n, &item, false)?;
                let code = self.block(b)?;
                self.scopes.pop();
                if stream {
                    Ok(format!(
                        "for row in data::rows({expr})?{{let v{id}=row?;{code}}}"
                    ))
                } else {
                    let value = if item == "Int" {
                        "entry.int()?"
                    } else {
                        "entry"
                    };
                    let kind = [ir::Kind::Int, ir::Kind::Float]
                        .into_iter()
                        .find(|k| k.ty() == item);
                    let rounds = if kind.is_some() || item.is_empty() {
                        let slow = format!("for entry in items.iter(){{let v{id}={value};{code}}}");
                        self.numbers(n, loops::Through::Array(kind), b, slow, before)
                    } else {
                        format!("for entry in items.iter(){{let v{id}={value};{code}}}")
                    };
                    Ok(format!(
                        "{{let items=match ({expr}){{Value::Array(items)=>items,x=>return Err(format!(\"expected Array, got {{}}\",x.ty()))}};{rounds}}}"
                    ))
                }
            }
            For(_, n, a, z, b) => {
                let (x, t) = self.expression(a)?;
                let (y, u) = self.expression(z)?;
                fits(&t, "Int")?;
                fits(&u, "Int")?;
                let before = self.parts().map(Cell::get);
                self.scopes.push(HashMap::new());
                let i = self.declare(n, "Int", false)?;
                let code = self.block(b)?;
                self.scopes.pop();
                let slow = format!("for i in range{{let v{i}=i;{code}}}");
                let rounds = self.numbers(n, loops::Through::Range, b, slow, before);
                Ok(format!(
                    "{{let range={}..{};{rounds}}}",
                    integer(&x),
                    integer(&y)
                ))
            }
        }
    }
    /// The parts of the runtime that a program may need.
    fn parts(&self) -> [&Cell<bool>; 12] {
        [
            &self.full_runtime,
            &self.uses_frame,
            &self.uses_stats,
            &self.uses_text,
            &self.uses_files,
            &self.uses_process,
            &self.uses_sqlite,
            &self.uses_html,
            &self.uses_ui,
            &self.uses_web,
            &self.uses_data,
            &self.uses_args,
        ]
    }
    /// A loop as plain arithmetic where that is possible. `slow` is the same loop in
    /// ordinary code, and `before` the parts of the runtime needed without it.
    fn numbers(
        &self,
        input: &str,
        through: loops::Through,
        body: &Block,
        slow: String,
        before: [bool; 12],
    ) -> String {
        let held = |n: &str| {
            self.var(n).map(|(slot, ty, mutable)| loops::Held {
                slot: *slot,
                ty,
                mutable: *mutable,
                packed: self.packed.contains(slot),
            })
        };
        let mut code = String::new();
        for plan in loops::plans(input, through, body, &self.bodies, &held) {
            let (when, fast) = loops::emit(&plan, through, &held, self.returns.is_none());
            if when.is_empty() {
                for (part, used) in self.parts().into_iter().zip(before) {
                    part.set(used)
                }
                return format!("{{{fast}}}");
            }
            code.push_str(&format!("if {when}{{{fast}}}else "))
        }
        format!("{code}{{{slow}}}")
    }
    fn assign(&self, n: &str, e: &Expr) -> R<String> {
        let (i, ty, m) = self.var(n).ok_or_else(|| format!("unknown variable {n}"))?;
        if !m {
            return Err(format!("'{n}' is immutable, declare with var"));
        }
        let (x, t) = self.expression(e)?;
        fits(&t, ty)?;
        self.validate_literal(e, ty)?;
        if let Some((op, args)) = e.update_of(n, ty) {
            let elem = collection(ty).1;
            if !elem.is_empty() {
                fits(&self.expression(args.last().unwrap())?.1, elem)?
            }
            let (value, before) = args.split_last().unwrap();
            let mut code = format!("let x={};", self.expression(value)?.0);
            let mut key = "";
            if let [e] = before {
                let x = self.expression(e)?.0;
                // The variable itself cannot be borrowed while it changes.
                let x = match e {
                    Expr::Name(k) if **k == *n => format!("&{x}"),
                    _ => borrowed(e, &x),
                };
                code = format!("let key={x};{code}");
                key = "key,"
            }
            let how = if op == "+" { "append" } else { op };
            return Ok(format!(
                "{{{code}x.check({elem:?})?;v{i}.{how}({key}x)?;}}"
            ));
        }
        if ty == "Int" {
            return Ok(format!("v{i}={};", integer(&x)));
        }
        if ty.contains('<') {
            return Ok(format!("v{i}=typed({x},{ty:?})?;"));
        }
        Ok(if t.is_empty() || ty.is_empty() {
            format!("{{let tmp={x};tmp.check(v{i}.ty())?;v{i}=tmp;}}")
        } else {
            format!("v{i}={x};")
        })
    }
}
pub fn built_in_type(t: &str) -> bool {
    matches!(
        t,
        "String"
            | "Int"
            | "Unit"
            | "ReadTask"
            | "Database"
            | "Array"
            | "Dict"
            | "Bool"
            | "Float32"
            | "Float64"
            | "Matrix"
            | "Tensor"
            | "Model"
            | "Layer"
            | "DataFrame"
            | "CsvScan"
            | "Missing"
    )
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
        Stmt::If(_, a, b) => returns(a) && returns(b),
        _ => false,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Runtime {
    Scalar,
    Full,
    Ui,
}
// SQLite and window runtimes link macOS system libraries in this version.
fn native_support(sqlite: bool, ui: bool, macos: bool) -> R<()> {
    if (sqlite || ui) && !macos {
        return Err(
            "native build of SQLite or window programs requires macOS in this version".into(),
        );
    }
    Ok(())
}
/// ui.rs with its page assets inlined: generated programs are compiled from stdin, where
/// `include_str!` has no directory to resolve "ui/..." against.
fn ui_source() -> String {
    let mut code = include_str!("ui.rs").to_owned();
    for (name, asset) in [
        ("ui/page.html", include_str!("ui/page.html")),
        ("ui/app.js", include_str!("ui/app.js")),
        ("ui/app.css", include_str!("ui/app.css")),
    ] {
        code = code.replace(&format!("include_str!({name:?})"), &format!("{asset:?}"));
    }
    code
}
fn source(block: &Block) -> R<(String, Runtime)> {
    let mut lower = Lower::default();
    let body = lower.program(block)?;
    native_support(
        lower.uses_sqlite.get(),
        lower.uses_ui.get(),
        cfg!(target_os = "macos"),
    )?;
    let runtime = if lower.uses_ui.get() {
        Runtime::Ui
    } else if lower.full_runtime.get() {
        Runtime::Full
    } else {
        Runtime::Scalar
    };
    let full = runtime != Runtime::Scalar;
    let init = if lower.uses_args.get() {
        "std::env::args().skip(1).collect()"
    } else {
        "vec![]"
    };
    let code = format!(
        r#"#![allow(dead_code,unused,unreachable_code)]
use std::rc::Rc;
enum ScalarError {{ Depth, Overflow, Zero }}
macro_rules! constant {{ ($s:literal)=>{{{{ thread_local!{{static TEXT:Value=Value::String($s.into())}} TEXT.with(|x|x.clone()) }}}} }}
impl From<ScalarError> for String {{
    #[cold] fn from(e:ScalarError)->Self {{ match e {{ ScalarError::Depth=>"call depth exceeded", ScalarError::Zero=>"division by zero", ScalarError::Overflow=>"integer overflow" }}.into() }}
}}
#[derive(Default)]
struct Vm{{workers:usize,args:Vec<String>,rng:u64,start:Option<std::time::Instant>}}
mod pool{{ {} }}
#[global_allocator] static MEMORY:pool::Pool=pool::Pool;
{}
{}
mod frame{{ {} }}
mod stats{{ {} }}
mod text{{ {} }}
mod files{{ {} }}
mod process{{ {} }}
mod math{{ {} }}
mod metal{{ {} }}
mod curves{{ {} }}
mod nn{{ {} }}
mod tensor{{ {} }}
mod autograd{{ {} }}
mod parallel{{ {} }}
mod sqlite{{ {} }}
mod html{{ {} }}
mod ui{{ {} }}
mod web{{ {} }}
mod data{{ {} }}
mod bytes{{ {} }}
mod cells{{ {} }}
mod groups{{ {} }}
mod columns{{ {} }}
fn boolean(x:Value)->R<bool>{{if let Value::Bool(b)=&x{{Ok(*b)}}else{{Err(format!("expected Bool, got {{}}",x.ty()))}}}}
fn typed(x:Value,t:&str)->R<Value>{{x.check(t)?;Ok(x)}}
{}
fn run(vm:&mut Vm,depth:usize)->R<()>{{ {} Ok(())}}
fn main(){{pool::own();let done=run(&mut Vm{{args:{init},..Vm::default()}},0);if let Err(e)=done.and(printed().map_err(|e|e.to_string())){{eprintln!("error: {{e}}");std::process::exit(1)}}}}
"#,
        include_str!("pool.rs"),
        include_str!("output.rs"),
        if full {
            concat!(
                include_str!("letters.rs"),
                include_str!("values.rs"),
                include_str!("fields.rs"),
                include_str!("structs.rs"),
                include_str!("native_runtime.rs")
            )
        } else {
            concat!(include_str!("letters.rs"), include_str!("scalar_runtime.rs"))
        },
        if lower.uses_frame.get() {
            include_str!("frame.rs")
        } else {
            ""
        },
        if lower.uses_stats.get() {
            include_str!("stats.rs")
        } else {
            ""
        },
        if lower.uses_text.get() {
            include_str!("text.rs")
        } else {
            ""
        },
        if lower.uses_files.get() {
            include_str!("files.rs")
        } else {
            ""
        },
        if lower.uses_process.get() {
            include_str!("process.rs")
        } else {
            ""
        },
        if full { include_str!("math.rs") } else { "" },
        if full { include_str!("metal.rs") } else { "" },
        if full { include_str!("curves.rs") } else { "" },
        if full { include_str!("nn.rs") } else { "" },
        if full { include_str!("tensor.rs") } else { "" },
        if full {
            include_str!("autograd.rs")
        } else {
            ""
        },
        if full {
            include_str!("parallel.rs")
        } else {
            ""
        },
        if lower.uses_sqlite.get() {
            include_str!("sqlite.rs")
        } else {
            "pub struct Database;"
        },
        if lower.uses_html.get() {
            include_str!("html.rs")
        } else {
            ""
        },
        if lower.uses_ui.get() {
            ui_source()
        } else {
            String::new()
        },
        if lower.uses_web.get() {
            include_str!("web.rs")
        } else {
            ""
        },
        if lower.uses_data.get() {
            include_str!("data.rs")
        } else {
            ""
        },
        if full { include_str!("bytes.rs") } else { "" },
        if lower.uses_frame.get() {
            include_str!("cells.rs")
        } else {
            ""
        },
        if lower.uses_frame.get() {
            include_str!("groups.rs")
        } else {
            ""
        },
        if lower.uses_frame.get() {
            include_str!("columns.rs")
        } else {
            ""
        },
        lower.functions,
        body
    );
    Ok((code, runtime))
}
pub fn validate(block: &Block) -> R<()> {
    Lower::default().program(block).map(drop)
}
/// Reads a program and checks all of it, so a mistake shows before any line has run.
pub fn load(file: &str) -> R<Block> {
    let block = modules::load(file).map_err(|e| editor::explain(file, e))?;
    validate(&block).map_err(|e| format!("{file}: {}", editor::explain(file, e)))?;
    Ok(block)
}
pub fn command(args: &[String], project_build: bool) -> R<()> {
    let file = args.get(1).ok_or("expected FILE.tai")?;
    if args[0] == "check" {
        if args.len() != 2 {
            return Err("usage: tai check FILE.tai".into());
        }
        load(file)?;
        println!("checked {file}");
        return Ok(());
    }
    if !cfg!(target_os = "macos") && args[2..].iter().any(|a| a == "--app") {
        return Err("--app requires macOS".into());
    }
    let mut native = false;
    let mut app = false;
    let mut release = false;
    let mut dst = PathBuf::from(file).with_extension("");
    let mut iter = args[2..].iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--native" => native = true,
            // Embed mode reuses this runtime as built, so --release only affects --native.
            "--release" => release = true,
            "--app" => app = true,
            "-o" => dst = iter.next().ok_or("missing output path")?.into(),
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    let job = if native {
        let block = modules::load(file).map_err(|e| editor::explain(file, e))?;
        let (code, runtime) =
            source(&block).map_err(|e| format!("{file}: {}", editor::explain(file, e)))?;
        Job::Native {
            code,
            runtime,
            release,
        }
    } else {
        let files = modules::sources(file).map_err(|e| editor::explain(file, e))?;
        // The runtime would only meet these errors when the program runs.
        let explained = |e| format!("{file}: {}", editor::explain(file, e));
        let block = embed::block(&files).map_err(explained)?;
        validate(&block).map_err(explained)?;
        Job::Embed {
            runtime: runtime()?,
            payload: embed::encode(&files),
            window: uses_window(&block),
        }
    };
    if app {
        if !job.window() {
            return Err("--app requires a Tai window".into());
        }
        if dst.extension().is_none_or(|x| x != "app") {
            dst.as_mut_os_string().push(".app")
        }
    } else {
        dst = executable_name(dst, cfg!(windows));
    }
    let cache = if project_build && !app {
        Some(Cache::new(&dst, job.key()?)?)
    } else {
        None
    };
    if cache.as_ref().is_some_and(|c| c.hit) {
        println!("fresh {}", dst.display());
        return Ok(());
    }
    if cache.is_none() && (dst.exists() || dst.is_symlink()) {
        return Err(format!(
            "{} already exists, choose a new -o path",
            dst.display()
        ));
    }
    let parent = dst.parent().ok_or("invalid output path")?;
    let tmp = parent.join(format!(".tai-build-{}", std::process::id()));
    fs::create_dir(&tmp).map_err(|e| e.to_string())?;
    let result = job.produce(&tmp).and_then(|binary| {
        if app {
            bundle(&binary, &tmp, &dst)
        } else if let Some(c) = &cache {
            c.publish(&binary, &dst)
        } else {
            fs::hard_link(&binary, &dst).map_err(|e| e.to_string())
        }
    });
    let _ = fs::remove_dir_all(&tmp);
    result?;
    println!("built {}", dst.display());
    Ok(())
}
// Windows only starts programs with an extension, so a bare output name gets `.exe`.
fn executable_name(mut dst: PathBuf, windows: bool) -> PathBuf {
    if windows && dst.extension().is_none() {
        dst.set_extension("exe");
    }
    dst
}
/// Code for a value that is only read, without a copy of the variable it is in.
fn borrowed(e: &Expr, x: &str) -> String {
    let variable = x.strip_suffix(".clone()");
    match variable.filter(|_| matches!(e, Expr::Name(_))) {
        Some(v) => format!("&{v}"),
        None => format!("&{x}"),
    }
}
/// The same in front of a call.
fn part_of(e: &Expr, x: &str) -> String {
    let variable = x.strip_suffix(".clone()");
    let variable = variable.filter(|_| matches!(e, Expr::Name(_) | Expr::Field(..)));
    variable.unwrap_or(x).to_string()
}
/// Whether the program calls one of these built-in names.
pub fn calls(block: &Block, names: &[&str]) -> bool {
    calls_where(block, &mut |n| names.contains(&n))
}
// Visits the name of every call until `hit` accepts one.
fn calls_where(block: &Block, hit: &mut dyn FnMut(&str) -> bool) -> bool {
    fn expr(e: &Expr, hit: &mut dyn FnMut(&str) -> bool) -> bool {
        use Expr::*;
        match e {
            Call(n, args) => hit(n) || args.iter().any(|e| expr(e, hit)),
            Dict(items) => items.iter().any(|(_, e)| expr(e, hit)),
            Array(items) => items.iter().any(|e| expr(e, hit)),
            Field(a, _) | Not(a) => expr(a, hit),
            Index(a, b) | Binary(_, a, b) => expr(a, hit) || expr(b, hit),
            Lit(_) | Name(_) => false,
        }
    }
    block.iter().any(|(_, s)| match s {
        Stmt::Import(_) | Stmt::Struct(..) | Stmt::Break | Stmt::Continue => false,
        Stmt::Def(_, f) => calls_where(&f.2, hit),
        Stmt::Bind(.., e) | Stmt::Set(_, e) | Stmt::Return(e) | Stmt::Eval(e) => expr(e, hit),
        Stmt::If(e, a, b) => expr(e, hit) || calls_where(a, hit) || calls_where(b, hit),
        Stmt::While(_, e, b) | Stmt::Each(_, _, e, b) => expr(e, hit) || calls_where(b, hit),
        Stmt::For(_, _, a, b, body) => expr(a, hit) || expr(b, hit) || calls_where(body, hit),
    })
}
// Mappers go first: parallel_map names one without calling it, and they call nothing.
// The explicit stack keeps a long chain of functions from exhausting the real one.
fn callees_first(block: &Block, functions: &HashMap<&str, usize>) -> Vec<usize> {
    let callees = |i: usize| {
        let mut found = vec![];
        if let Stmt::Def(_, f) = &block[i].1 {
            calls_where(&f.2, &mut |n| {
                found.extend(functions.get(n));
                false
            });
        }
        found.reverse();
        found
    };
    let mut roots: Vec<usize> = functions.values().copied().collect();
    roots.sort_unstable_by_key(|&i| {
        let mapper = matches!(&block[i].1, Stmt::Def(_, f) if ir::Plan::mapper(f).is_some());
        (!mapper, i)
    });
    let mut seen = std::collections::HashSet::new();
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
fn uses_window(block: &Block) -> bool {
    calls(block, &["window", "window_test"])
}
enum Job {
    Native {
        code: String,
        runtime: Runtime,
        release: bool,
    },
    Embed {
        // Read once, so the cache key and the output come from the same runtime.
        runtime: Vec<u8>,
        payload: Vec<u8>,
        window: bool,
    },
}
impl Job {
    fn window(&self) -> bool {
        match self {
            Job::Native { runtime, .. } => *runtime == Runtime::Ui,
            Job::Embed { window, .. } => *window,
        }
    }
    // What decides the output: the mode, its toolchain or runtime, and the program.
    fn key(&self) -> R<String> {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(env!("CARGO_PKG_VERSION"));
        match self {
            Job::Native {
                code,
                runtime: _runtime,
                release,
            } => {
                hash.update("native");
                hash.update([*release as u8]);
                hash.update(compiler_identity()?);
                hash.update(code.as_bytes());
                #[cfg(target_os = "macos")]
                if *_runtime != Runtime::Scalar {
                    hash.update(METAL_OBJECT);
                }
                #[cfg(target_os = "macos")]
                if *_runtime == Runtime::Ui {
                    hash.update(UI_OBJECT);
                }
            }
            Job::Embed {
                runtime, payload, ..
            } => {
                hash.update("embed");
                hash.update(Sha256::digest(runtime));
                hash.update(payload);
            }
        }
        Ok(format!("{:x}", hash.finalize()))
    }
    // Writes the finished executable inside the private staging directory.
    fn produce(self, tmp: &std::path::Path) -> R<PathBuf> {
        let binary = tmp.join("program");
        match self {
            Job::Native {
                code,
                runtime,
                release,
            } => compile(&code, &binary, tmp, release, runtime)?,
            Job::Embed {
                runtime, payload, ..
            } => {
                let built = embed::inject(runtime, payload)?;
                let mut options = fs::OpenOptions::new();
                options.write(true).create_new(true);
                // Executable for everyone the umask allows, like a linker's output.
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o777);
                options
                    .open(&binary)
                    .and_then(|mut f| f.write_all(&built))
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(binary)
    }
}
// The running `tai` is the runtime every embedded program is built from.
fn runtime() -> R<Vec<u8>> {
    std::env::current_exe()
        .and_then(fs::read)
        .map_err(|e| format!("cannot read the tai runtime: {e}"))
}
fn compile(
    code: &str,
    binary: &std::path::Path,
    _tmp: &std::path::Path,
    release: bool,
    _runtime: Runtime,
) -> R<()> {
    let mut command = Command::new("rustc");
    #[cfg(target_os = "macos")]
    if _runtime != Runtime::Scalar {
        if _runtime == Runtime::Ui {
            let object = _tmp.join("tai-ui.o");
            fs::write(&object, UI_OBJECT).map_err(|e| e.to_string())?;
            command
                .arg("-C")
                .arg(format!("link-arg={}", object.display()));
        }
        let object = _tmp.join("tai-metal.o");
        fs::write(&object, METAL_OBJECT).map_err(|e| e.to_string())?;
        command
            .arg("-lobjc")
            .arg("-C")
            .arg(format!("link-arg={}", object.display()));
    }
    // Reserve extra stack for nested calls in generated Windows binaries.
    #[cfg(windows)]
    command.arg(if cfg!(target_env = "msvc") {
        "-Clink-arg=/STACK:8388608"
    } else {
        "-Clink-arg=-Wl,--stack,8388608"
    });
    let mut child = command
        .args([
            "--edition=2024",
            "--crate-name=tai_app",
            "-Cpanic=abort",
            "-Cstrip=symbols",
            if release {
                "-Copt-level=3"
            } else {
                "-Copt-level=0"
            },
            "-",
            "-o",
        ])
        .arg(binary)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("rustc required for native build: {e}"))?;
    let written = child.stdin.take().unwrap().write_all(code.as_bytes());
    let status = child.wait().map_err(|e| e.to_string())?;
    written.map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("native build failed".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
const UI_OBJECT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tai-ui.o"));
#[cfg(target_os = "macos")]
const METAL_OBJECT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tai-metal.o"));
struct Cache {
    stamp: PathBuf,
    key: String,
    previous: Option<String>,
    hit: bool,
}
fn digest_file(file: &std::path::Path) -> R<String> {
    use sha2::{Digest, Sha256};
    let mut f = fs::File::open(file).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", h.finalize()))
}
// Ask rustup on each invocation so directory and environment overrides still apply.
// Only use file identities for standard macOS rustup layouts. Wrappers need -vV.
#[cfg(target_os = "macos")]
fn rustup_identity() -> Option<Vec<u8>> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let proxy = std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join("rustc"))
        .find(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })?;
    let manager = proxy.canonicalize().ok()?;
    if !proxy.is_symlink() || manager.file_name()? != "rustup" {
        return None;
    }
    let result = Command::new(&manager)
        .args(["which", "rustc"])
        .output()
        .ok()?;
    if !result.status.success() {
        return None;
    }
    let path = PathBuf::from(std::str::from_utf8(&result.stdout).ok()?.trim_end());
    if !path.is_absolute() || !path.ends_with("bin/rustc") || path.is_symlink() {
        return None;
    }
    let lib = path.parent()?.parent()?.join("lib");
    let mut drivers = vec![];
    for entry in fs::read_dir(&lib).ok()? {
        let file = entry.ok()?.path();
        let name = file.file_name()?.to_str()?;
        if name.starts_with("librustc_driver-") && name.ends_with(".dylib") {
            drivers.push(file);
        }
    }
    if drivers.len() != 1 {
        return None;
    }
    let mut id = b"rustup-mac-v1".to_vec();
    for file in [manager, path, drivers.pop()?, lib.join("libLLVM.dylib")] {
        let m = file.metadata().ok()?;
        if !m.is_file() {
            return None;
        }
        id.extend_from_slice(file.as_os_str().as_encoded_bytes());
        id.push(0);
        for n in [
            m.dev(),
            m.ino(),
            m.len(),
            m.ctime() as u64,
            m.ctime_nsec() as u64,
            m.mtime() as u64,
            m.mtime_nsec() as u64,
        ] {
            id.extend_from_slice(&n.to_le_bytes());
        }
    }
    Some(id)
}
fn compiler_identity() -> R<Vec<u8>> {
    #[cfg(target_os = "macos")]
    if let Some(id) = rustup_identity() {
        return Ok(id);
    }
    let info = Command::new("rustc")
        .arg("-vV")
        .output()
        .map_err(|e| format!("rustc required: {e}"))?;
    if !info.status.success() {
        return Err("cannot determine rustc version".into());
    }
    Ok(info.stdout)
}
impl Cache {
    fn new(dst: &std::path::Path, key: String) -> R<Self> {
        let stamp = dst.with_extension("tai-cache");
        if dst.is_symlink() || stamp.is_symlink() {
            return Err("build output cannot be a symlink".into());
        }
        let old = if stamp.exists() {
            fs::read_to_string(&stamp).map_err(|e| e.to_string())?
        } else {
            String::new()
        };
        if stamp.exists() && !old.starts_with("tai-build-v1 ") {
            return Err(format!("unrecognized cache file {}", stamp.display()));
        }
        let previous = if dst.exists() {
            Some(digest_file(dst)?)
        } else {
            None
        };
        let mut hit = false;
        if let Some(id) = &previous {
            if old.split_whitespace().nth(2) != Some(id) {
                return Err(format!(
                    "{} is not an unchanged Tai build, choose -o PATH",
                    dst.display()
                ));
            }
            hit = old == format!("tai-build-v1 {key} {id}\n");
        }
        Ok(Self {
            stamp,
            key,
            previous,
            hit,
        })
    }
    fn publish(&self, binary: &std::path::Path, dst: &std::path::Path) -> R<()> {
        let id = digest_file(binary)?;
        if let Some(old) = &self.previous {
            if dst.is_symlink() || digest_file(dst)? != *old {
                return Err("output changed during build".into());
            }
            fs::rename(binary, dst).map_err(|e| e.to_string())?;
        } else {
            fs::hard_link(binary, dst).map_err(|e| e.to_string())?
        }
        project::replace(&self.stamp, &format!("tai-build-v1 {} {id}\n", self.key))
    }
}

// Build in a private staging directory. Publish only a complete signed bundle,
// without overwriting another application or a pre-existing symlink.
fn bundle(binary: &std::path::Path, tmp: &std::path::Path, dst: &std::path::Path) -> R<()> {
    use sha2::{Digest, Sha256};
    let name = dst
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("invalid app name")?;
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err("invalid app name".into());
    }
    let id = format!("local.tai.app-{:x}", Sha256::digest(name.as_bytes()));
    let escaped = name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let compiler_version = env!("CARGO_PKG_VERSION");
    let info = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>TaiApp</string>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleName</key><string>{escaped}</string>
<key>CFBundleDisplayName</key><string>{escaped}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>{compiler_version}</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>"#
    );
    let stage = tmp.join("TaiApp.app");
    let contents = stage.join("Contents");
    let mac = contents.join("MacOS");
    fs::create_dir_all(&mac).map_err(|e| e.to_string())?;
    fs::write(contents.join("Info.plist"), info).map_err(|e| e.to_string())?;
    fs::rename(binary, mac.join("TaiApp")).map_err(|e| e.to_string())?;
    let output = Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(&stage)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    fs::create_dir(dst).map_err(|e| e.to_string())?;
    if let Err(e) = fs::rename(contents, dst.join("Contents")) {
        let _ = fs::remove_dir(dst);
        return Err(e.to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{executable_name, native_support, reserved, ui_source};
    use std::{collections::BTreeSet, fs, path::PathBuf};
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
    #[test]
    fn windows_outputs_get_exe() {
        let name = |p: &str, windows| executable_name(PathBuf::from(p), windows);
        assert_eq!(name("dir/app", true), PathBuf::from("dir/app.exe"));
        assert_eq!(name("dir/app.exe", true), PathBuf::from("dir/app.exe"));
        assert_eq!(name("dir/app.bin", true), PathBuf::from("dir/app.bin"));
        assert_eq!(name("dir/app", false), PathBuf::from("dir/app"));
        assert_eq!(
            name("build/debug/ไทย", true),
            PathBuf::from("build/debug/ไทย.exe")
        );
    }
    #[test]
    fn ui_source_inlines_every_asset() {
        let code = ui_source();
        assert!(!code.contains("include_str!(\""), "an asset is not inlined");
        assert!(code.contains("X-Tai-Token"));
    }
    #[test]
    fn native_support_needs_macos_for_sqlite_and_windows() {
        assert!(native_support(false, false, false).is_ok());
        assert!(native_support(true, false, true).is_ok());
        assert!(native_support(false, true, true).is_ok());
        for (sqlite, ui) in [(true, false), (false, true), (true, true)] {
            assert_eq!(
                native_support(sqlite, ui, false).unwrap_err(),
                "native build of SQLite or window programs requires macOS in this version"
            );
        }
    }
}
