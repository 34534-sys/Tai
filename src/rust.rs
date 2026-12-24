// Rust code for whole programs, made from units in which every value has a type (`code.rs`).
// Each unit becomes a function and each statement a block, in which the parts of expressions
// get names in the order in which they are found: `t1`, `t2` and so on. What the code calls
// is the module `t` of generated programs, from `typed_runtime.rs` and `typed_values.rs`.
//
// A value that is only looked at stays where it is, and the code borrows it from there.
// `moves` has found the values that nobody reads any more. They move on instead.
use crate::code::{
    Act, Checks, Draft, Kind, Look, Node, Program, Root, Step, Structs, Ty, Types, Var, counted,
};
use crate::compiler::Needs;
use crate::ir::{self, Math, Op};
use crate::parser::{Block, Operator};
use crate::{Str, Value, moves};
use std::{collections::HashMap, fmt::Write as _, rc::Rc};

#[cfg(test)]
mod tests;

/// All functions of a program. `run` is the one to start with. None: something in it cannot
/// be said with types.
pub fn write(
    block: &Block,
    functions: &ir::Functions,
    structs: &Structs,
    needs: &Needs,
) -> Option<String> {
    let look = Look {
        most: usize::MAX,
        general: false,
        lasting: false,
    };
    let mut types = Types::default();
    let program = Program::new(Root::Whole(block), functions, structs, &mut types, look)?;
    let mut writer = Writer {
        units: &program.units,
        types: program.types,
        needs,
        code: String::new(),
        texts: HashMap::new(),
        names: HashMap::new(),
        vars: &[],
        result: &Ty::Never,
        last: 0,
        understood: true,
    };
    let mut all = String::new();
    for (i, used) in used(&program.units).into_iter().enumerate() {
        if used {
            all += &writer.unit(i)
        }
    }
    all += &writer.shapes();
    all += &writer.start();
    writer.understood.then_some(all)
}
/// The units that the program gets to.
fn used(units: &[Draft]) -> Vec<bool> {
    fn inside(x: &Node, calls: &mut Vec<usize>) {
        if let Kind::Call(u, ..) = x.kind {
            calls.push(u)
        }
        for x in x.children() {
            inside(x, calls)
        }
    }
    fn within(steps: &[Step], calls: &mut Vec<usize>) {
        for (_, act) in steps {
            for x in act.nodes() {
                inside(x, calls)
            }
            for b in act.blocks() {
                within(b, calls)
            }
        }
    }
    let mut used = vec![false; units.len()];
    let mut next = vec![0];
    while let Some(u) = next.pop() {
        if !std::mem::replace(&mut used[u], true) {
            within(&units[u].unit.body, &mut next)
        }
    }
    used
}

/// What an expression has become.
enum Got {
    /// Code for a number, a Bool or (), to be used once. Nothing that comes later changes it.
    Number(String),
    /// Code for a value that belongs to somebody else, and the variable that it is in.
    Lent(String, Option<usize>),
    /// Code for a value of its own, to be used once.
    Own(String),
}
impl Got {
    fn nothing() -> Self {
        Self::Number("()".into())
    }
    fn code(&self) -> &str {
        let (Self::Number(c) | Self::Lent(c, _) | Self::Own(c)) = self;
        c
    }
    fn root(&self) -> Option<usize> {
        match self {
            Self::Lent(_, root) => *root,
            _ => None,
        }
    }
}
/// The word for a type in the names of functions in `t`.
fn word(ty: &Ty) -> &'static str {
    match ty {
        Ty::Never | Ty::Unit => "unit",
        Ty::Int => "int",
        Ty::Real => "real",
        Ty::Bool => "bool",
        Ty::Text => "text",
        Ty::List(_) => "list",
        Ty::Dict(_) => "dict",
        Ty::Struct(_) => "record",
        Ty::Any => "any",
    }
}
/// The variable of a place.
fn root(place: &Node) -> usize {
    match &place.kind {
        Kind::Var(v) => *v,
        Kind::Field(x, _) => root(x),
        Kind::Element(p) | Kind::Lookup(p, _) => root(&p[0]),
        _ => unreachable!("{place:?} is no place"),
    }
}
/// Whether something is taken away from the variable.
fn takes(x: &Node, var: usize) -> bool {
    matches!(&x.kind, Kind::Take(place) if root(place) == var)
        || x.children().iter().any(|x| takes(x, var))
}
/// Whether all keys of a place but the first one are there already.
fn is_simple(place: &Node) -> bool {
    let known = |x: &&Node| matches!(x.kind, Kind::Const(_) | Kind::Var(_) | Kind::Given(_));
    moves::keys(place).iter().skip(1).all(known)
}

struct Writer<'a> {
    units: &'a [Draft],
    types: &'a Types,
    needs: &'a Needs,
    code: String,
    /// Texts that the program contains, by their number.
    texts: HashMap<Str, usize>,
    names: HashMap<Rc<str>, usize>,
    vars: &'a [Var],
    /// What the function gives.
    result: &'a Ty,
    /// The number of the last name.
    last: usize,
    understood: bool,
}
/// Adds to the code.
macro_rules! put {
    ($to:expr, $($code:tt)*) => {
        write!($to.code, $($code)*).expect("a text takes everything")
    };
}
impl<'a> Writer<'a> {
    fn unit(&mut self, i: usize) -> String {
        let unit = &self.units[i].unit;
        self.vars = &unit.vars;
        self.result = &unit.result;
        self.last = 0;
        let mut head = format!("fn u{i}(vm:&mut Vm,depth:usize");
        for (v, (ty, takes)) in unit.args.iter().zip(&unit.takes).enumerate() {
            let how = match (counted(ty), takes) {
                (false, _) => "",
                (true, false) => "&",
                (true, true) => {
                    head += &format!(",mut v{v}:{}", self.rust(ty));
                    continue;
                }
            };
            head += &format!(",v{v}:{how}{}", self.rust(ty))
        }
        let result = self.rust(&unit.result);
        head += &format!(")->t::Q<{result}>{{");
        self.steps(&unit.body);
        let body = std::mem::take(&mut self.code);
        // Only these words are followed by a bracket right away.
        for (name, what) in [("c", "&c["), ("k", "k[")] {
            if body.contains(what) || name == "c" && body.contains("c[") {
                head += &format!("let {name}=vm.{name};")
            }
        }
        let end = match unit.result {
            Ty::Unit | Ty::Never => "Ok(())",
            Ty::Any => "Ok(Value::Unit)",
            _ => "unreachable!()",
        };
        format!("{head}{body}{end}}}\n")
    }
    fn shapes(&self) -> String {
        let mut all = String::new();
        for (i, record) in self.types.records.iter().enumerate() {
            let shape = record.schema.shape;
            all += &format!(
                "static S{i}:Shape=Shape{{name:{:?},fields:&{:?}}};\n",
                shape.name, shape.fields
            )
        }
        all
    }
    /// The function that makes all texts and names, and then goes on with the program.
    fn start(&self) -> String {
        fn row<T: AsRef<str>>(all: &HashMap<T, usize>) -> String {
            let mut all: Vec<_> = all.iter().map(|(s, i)| (i, s.as_ref())).collect();
            all.sort_unstable();
            let all: Vec<_> = all.iter().map(|(_, s)| format!("{s:?}.into()")).collect();
            all.join(",")
        }
        let (texts, names) = (row(&self.texts), row(&self.names));
        format!(
            "fn run(vm:&mut Vm,depth:usize)->R<()>{{let c:[Str;{}]=[{texts}];\
             let k:[Rc<str>;{}]=[{names}];vm.c=Box::leak(Box::new(c));\
             vm.k=Box::leak(Box::new(k));u0(vm,depth).map_err(String::from)}}\n",
            self.texts.len(),
            self.names.len(),
        )
    }
    /// The type in Rust.
    fn rust(&self, ty: &Ty) -> &'static str {
        if !matches!(
            ty,
            Ty::Never | Ty::Unit | Ty::Int | Ty::Real | Ty::Bool | Ty::Text
        ) {
            self.needs.full.set(true)
        }
        match ty {
            Ty::Never | Ty::Unit => "()",
            Ty::Int => "i64",
            Ty::Real => "f64",
            Ty::Bool => "bool",
            Ty::Text => "Str",
            Ty::List(_) => "Rc<Buffer>",
            Ty::Dict(_) => "Rc<Fields>",
            Ty::Struct(_) => "Struct",
            Ty::Any => "Value",
        }
    }
    fn new_name(&mut self) -> String {
        self.last += 1;
        format!("t{}", self.last)
    }
    /// Evaluates the code here and gives its name.
    fn named(&mut self, code: impl std::fmt::Display) -> String {
        let name = self.new_name();
        put!(self, "let {name}={code};");
        name
    }
    /// The same for code that is used more than once, unless that is only a name or number.
    fn again(&mut self, code: String) -> String {
        if code.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return code;
        }
        self.named(code)
    }
    fn text(&mut self, s: &Str) -> String {
        let next = self.texts.len();
        format!("c[{}]", self.texts.entry(s.clone()).or_insert(next))
    }
    fn name(&mut self, s: &Rc<str>) -> String {
        let next = self.names.len();
        format!("k[{}]", self.names.entry(s.clone()).or_insert(next))
    }
    /// Something here cannot be said.
    fn unknown(&mut self) -> Got {
        self.understood = false;
        Got::nothing()
    }
}

// What code says about a value.
impl Writer<'_> {
    /// Whether one type never becomes the other, so that a check has failed before.
    fn differs(from: &Ty, to: &Ty) -> bool {
        let any = *from == Ty::Any || *to == Ty::Any;
        *from == Ty::Never || !any && word(from) != word(to)
    }
    /// A value of its own of the second type, from one of the first.
    fn own(&self, got: Got, from: &Ty, to: &Ty) -> String {
        if Self::differs(from, to) {
            return format!("t::never::<{}>()", self.rust(to));
        }
        let (a, b) = (word(from), word(to));
        let code = match got {
            Got::Lent(c, _) if a == "any" && b != a && counted(to) => {
                return format!("t::as_{b}(&{c}).clone()");
            }
            Got::Lent(c, _) if counted(to) || b == a => format!("{c}.clone()"),
            Got::Number(c) | Got::Own(c) | Got::Lent(c, _) => c,
        };
        if a == b {
            return code;
        }
        if a == "any" {
            return match counted(to) {
                true => format!("t::to_{b}({code})"),
                false => format!("t::{b}(&{code})"),
            };
        }
        let kind = match from {
            Ty::Int => "Int",
            Ty::Real => "F64",
            Ty::Bool => "Bool",
            Ty::Text => "String",
            Ty::List(_) => "Array",
            Ty::Dict(_) => "Dict",
            Ty::Struct(_) => "Struct",
            _ => return format!("{{{code};Value::Unit}}"),
        };
        format!("Value::{kind}({code})")
    }
    /// A reference to the value as the second type.
    fn lend(&self, got: &Got, from: &Ty, to: &Ty) -> String {
        if Self::differs(from, to) {
            return format!("&t::never::<{}>()", self.rust(to));
        }
        let (a, b, code) = (word(from), word(to), got.code());
        if a == b {
            format!("&{code}")
        } else if a == "any" {
            format!("t::as_{b}(&{code})")
        } else {
            format!("&{}", self.value(got, from))
        }
    }
    /// The value for a function that takes any, without an owner more.
    fn value(&self, got: &Got, ty: &Ty) -> String {
        let by = if counted(ty) { "&" } else { "" };
        format!("t::lend_{}({by}{})", word(ty), got.code())
    }
    /// All of them as a slice.
    fn values(&self, all: &[Got], nodes: &[Node]) -> String {
        let all = all.iter().zip(nodes);
        let all: Vec<_> = all.map(|(got, x)| self.value(got, &x.ty)).collect();
        format!("t::all(&[{}])", all.join(","))
    }
    /// The value for later. It gets an owner more if one of the others takes something away
    /// from the variable that it is in, or if this variable changes.
    fn stay<'n>(
        &mut self,
        got: Got,
        others: impl IntoIterator<Item = &'n Node>,
        changes: Option<usize>,
    ) -> Got {
        match got {
            Got::Lent(code, Some(v))
                if changes == Some(v) || others.into_iter().any(|x| takes(x, v)) =>
            {
                Got::Own(self.named(format!("{code}.clone()")))
            }
            got => got,
        }
    }
    /// Values that must all be there before somebody looks at them.
    fn look(&mut self, all: &[Node], changes: Option<usize>) -> Vec<Got> {
        let mut found = vec![];
        for (i, x) in all.iter().enumerate() {
            let got = self.eval(x);
            found.push(self.stay(got, &all[i + 1..], changes))
        }
        found
    }
    /// A value of its own that stays as it is while more is found.
    fn kept(&mut self, x: &Node, to: &Ty) -> String {
        let got = self.eval(x);
        let number = matches!(got, Got::Number(_));
        let code = self.own(got, &x.ty, to);
        if number || matches!(x.kind, Kind::Const(_)) {
            return code;
        }
        self.named(code)
    }
    fn number(&mut self, x: &Node) -> String {
        let got = self.eval(x);
        got.code().to_owned()
    }
    /// A text as `&str`.
    fn letters<'n>(
        &mut self,
        x: &Node,
        others: impl IntoIterator<Item = &'n Node>,
        changes: Option<usize>,
    ) -> String {
        if let Kind::Const(Value::String(s)) = &x.kind {
            return format!("{:?}", s.as_str());
        }
        let got = self.eval(x);
        let got = self.stay(got, others, changes);
        self.lend(&got, &x.ty, &Ty::Text)
    }
    /// A block that gives a value of its own.
    fn block(&mut self, x: &Node, to: &Ty) {
        put!(self, "{{");
        let got = self.eval(x);
        let code = self.own(got, &x.ty, to);
        put!(self, "{code}}}")
    }
}

// Expressions.
impl Writer<'_> {
    fn eval(&mut self, x: &Node) -> Got {
        let got = self.open_eval(x);
        if x.ty == Ty::Never {
            put!(self, "unreachable!();");
            return Got::nothing();
        }
        got
    }
    fn open_eval(&mut self, x: &Node) -> Got {
        match &x.kind {
            Kind::Const(v) => match v {
                Value::Int(i) if *i < 0 => Got::Number(format!("({i}i64)")),
                Value::Int(i) => Got::Number(format!("{i}i64")),
                Value::F64(f) => Got::Number(format!("f64::from_bits({}u64)", f.to_bits())),
                Value::Bool(b) => Got::Number(b.to_string()),
                Value::String(s) => Got::Lent(self.text(s), None),
                _ => self.unknown(),
            },
            Kind::Var(_) if !counted(&x.ty) && word(&x.ty) == "unit" => Got::nothing(),
            Kind::Var(v) if counted(&x.ty) => Got::Lent(format!("v{v}"), Some(*v)),
            Kind::Var(v) => Got::Number(format!("v{v}")),
            Kind::Given(_) if counted(&x.ty) => Got::Own("g0".into()),
            Kind::Given(_) => Got::Number("g0".into()),
            Kind::Calc(op, p) => {
                let (a, b) = (self.number(&p[0]), self.number(&p[1]));
                let real = x.ty == Ty::Real;
                match op {
                    Op::Add | Op::Sub | Op::Mul if real => {
                        let op = Operator::Calc(*op).text();
                        return Got::Number(format!("({a} {op} {b})"));
                    }
                    _ => {}
                }
                let f = match op {
                    Op::Add => "add",
                    Op::Sub => "sub",
                    Op::Mul => "mul",
                    Op::Div => "div",
                    Op::Rem => "rem",
                };
                let kind = if real { "_real" } else { "" };
                Got::Number(self.named(format!("t::{f}{kind}({a},{b})?")))
            }
            Kind::Float(x) => Got::Number(format!("({} as f64)", self.number(x))),
            Kind::Compare(test, p) => {
                let (a, b) = (self.number(&p[0]), self.number(&p[1]));
                let test = Operator::Test(*test).text();
                Got::Number(format!("({a} {test} {b})"))
            }
            Kind::Same(equal, p) => {
                let a = self.letters(&p[0], [&p[1]], None);
                let b = self.letters(&p[1], [], None);
                let not = if *equal { "" } else { "!" };
                Got::Number(self.named(format!("{not}t::same({a},{b})")))
            }
            Kind::And(p) | Kind::Or(p) => {
                let name = self.new_name();
                put!(self, "let {name}=(");
                self.block(&p[0], &Ty::Bool);
                let op = match x.kind {
                    Kind::And(_) => "&&",
                    _ => "||",
                };
                put!(self, "){op}(");
                self.block(&p[1], &Ty::Bool);
                put!(self, ");");
                Got::Number(name)
            }
            Kind::Not(x) => Got::Number(format!("(!{})", self.number(x))),
            Kind::Join(parts) => self.join(parts),
            Kind::Length(a) => {
                let got = self.eval(a);
                let f = if a.ty == Ty::Text { "count" } else { "len" };
                Got::Number(self.named(format!("{}.{f}() as i64", got.code())))
            }
            Kind::Letter(p) => {
                let got = self.eval(&p[0]);
                let got = self.stay(got, [&p[1]], None);
                let i = self.number(&p[1]);
                Got::Own(self.named(format!("t::letter(&{},{i})?", got.code())))
            }
            Kind::Has(p) => {
                let got = self.eval(&p[0]);
                let got = self.stay(got, [&p[1]], None);
                let key = self.letters(&p[1], [], None);
                Got::Number(self.named(format!("{}.contains_key({key})", got.code())))
            }
            Kind::Field(..) | Kind::Element(_) | Kind::Lookup(..) => self.find(x, &mut None),
            Kind::Make(id, args, checks) => self.make(*id, args, checks),
            Kind::List(items) => {
                let Ty::List(elem) = &x.ty else {
                    return self.unknown();
                };
                let kind = match **elem {
                    Ty::Int => "Int",
                    Ty::Real => "Real",
                    Ty::Bool => "Bool",
                    _ => "",
                };
                let to = if kind.is_empty() { &Ty::Any } else { elem };
                let all: Vec<_> = items.iter().map(|x| self.kept(x, to)).collect();
                let all = all.join(",");
                self.needs.full.set(true);
                let new = match **elem {
                    Ty::Int | Ty::Real | Ty::Bool => format!("Buffer::{kind}(vec![{all}])"),
                    Ty::Text | Ty::List(_) | Ty::Dict(_) | Ty::Struct(_) => {
                        format!("Buffer::Mixed(vec![{all}])")
                    }
                    _ => format!("Buffer::from(Vec::<Value>::from([{all}]))"),
                };
                Got::Own(self.named(format!("Rc::new({new})")))
            }
            Kind::Dict(items) => {
                let mut all = vec![];
                for (name, x) in items {
                    all.push((name, self.kept(x, &Ty::Any)))
                }
                all.sort_unstable_by_key(|(name, _)| *name);
                let mut code = vec![];
                for (name, x) in all {
                    code.push(format!("({}.clone(),{x})", self.name(name)))
                }
                self.needs.full.set(true);
                Got::Own(self.named(format!("t::fields([{}])", code.join(","))))
            }
            Kind::Math(f, x) => {
                let x = self.number(x);
                let f = match f {
                    Math::Real => return Got::Number(x),
                    Math::Abs => "abs",
                    Math::Sqrt => "sqrt",
                    Math::Sin => "sin",
                    Math::Cos => "cos",
                    Math::Exp => "exp",
                    Math::Log => "ln",
                };
                Got::Number(self.named(format!("f64::{f}({x})")))
            }
            Kind::Power(p) => {
                let (a, b) = (self.number(&p[0]), self.number(&p[1]));
                Got::Number(self.named(format!("t::power({a},{b})")))
            }
            Kind::Whole(x, nearest) => {
                let x = self.number(x);
                Got::Number(self.named(format!("t::whole({x},{nearest})?")))
            }
            Kind::Random => {
                self.needs.full.set(true);
                Got::Number(self.named("math::random(&mut vm.rng)"))
            }
            Kind::Call(u, args, checks) => self.call(*u, args, checks),
            Kind::Checked(t, a) => self.checked(t, a, &x.ty),
            Kind::Attempt(a) => {
                self.needs.full.set(true);
                self.needs.data.set(true);
                let name = self.new_name();
                put!(
                    self,
                    "let {name}=t::to_dict(data::result((||->t::Q<Value>{{Ok("
                );
                self.block(a, &Ty::Any);
                put!(self, ")}})().map_err(String::from)));");
                Got::Own(name)
            }
            Kind::Take(place) => {
                let mut keys = self.keys(place);
                Got::Own(self.taken(place, &mut keys))
            }
            Kind::Changed(f, a, rest) => {
                let (var, now) = match &a.kind {
                    Kind::Take(place) => {
                        let v = root(place);
                        let read = || rest.iter().any(|x| moves::mentions(x, v));
                        let whole = matches!(place.kind, Kind::Var(_));
                        (Some(v), !whole && is_simple(place) && !read())
                    }
                    _ => (None, true),
                };
                let new = self.new_name();
                let mut later = None;
                match &a.kind {
                    Kind::Take(place) if !now => {
                        // It is found before all others, and taken after them.
                        let mut keys = Some(vec![]);
                        self.find(place, &mut keys);
                        later = Some((place, keys.unwrap_or_default()))
                    }
                    _ => {
                        let got = self.eval(a);
                        let code = self.own(got, &a.ty, &a.ty);
                        put!(self, "let mut {new}={code};")
                    }
                }
                let code = self.change(f, &a.ty, rest, &x.ty, var);
                if let Some((place, mut keys)) = later {
                    let code = self.spot_taken(place, &mut keys);
                    put!(self, "let mut {new}={code};")
                }
                self.code += &code(&format!("&mut {new}"));
                Got::Own(new)
            }
            Kind::AnyCalc(..) | Kind::AnyTest(..) => {
                let (op, p) = match &x.kind {
                    Kind::AnyCalc(op, p) => (Operator::Calc(*op), p),
                    Kind::AnyTest(test, p) => (Operator::Test(*test), p),
                    _ => return self.unknown(),
                };
                let all = self.look(&**p, None).into_iter().zip(&**p);
                let all: Vec<_> = all.map(|(got, x)| self.own(got, &x.ty, &Ty::Any)).collect();
                self.needs.full.set(true);
                let (a, b, op) = (&all[0], &all[1], op.text());
                Got::Own(self.named(format!("combined({a},{op:?},{b})?")))
            }
            Kind::AnyIndex(p) => {
                let all = self.look(&**p, None);
                let a = self.lend(&all[0], &p[0].ty, &Ty::Any);
                let b = self.lend(&all[1], &p[1].ty, &Ty::Any);
                self.needs.full.set(true);
                Got::Own(self.named(format!("index({a},{b})?")))
            }
            Kind::AnyField(a, key) => {
                let got = self.eval(a);
                let a = self.lend(&got, &a.ty, &Ty::Any);
                self.needs.full.set(true);
                Got::Own(self.named(format!("field({a},{key:?})?")))
            }
            Kind::Column(f, a, key) => {
                let got = self.eval(a);
                let a = self.lend(&got, &a.ty, &Ty::Any);
                let of_table = if &**f == "sum" {
                    format!("df.sum_column({key:?})")
                } else {
                    self.needs.stats.set(true);
                    format!("stats::mean_column(df,{key:?})")
                };
                let other = self.needs.outside(f, 1, None, "&[x]");
                Got::Own(self.named(format!(
                    "match {a}{{Value::Frame(df)=>{of_table}?,\
                     x=>{{let x=field(x,{key:?})?;{other}?}}}}"
                )))
            }
            Kind::Outside(f, args) => {
                let all = self.look(args, None);
                let inputs = self.values(&all, args);
                let model = match args.first().map(|x| &x.ty) {
                    Some(Ty::Any) => None,
                    _ => Some(false),
                };
                let code = self.needs.outside(f, args.len(), model, &inputs);
                self.outcome(format!("{code}?"), &x.ty)
            }
            Kind::Caller(f, inputs, call) => self.caller(f, inputs, call, &x.ty),
            Kind::Interpret(..) => self.unknown(),
            Kind::Dead(parts) => {
                for x in parts {
                    self.eval(x);
                    if x.ty == Ty::Never {
                        break;
                    }
                }
                Got::nothing()
            }
        }
    }
    /// What code for a `Value` gives, when its type is known.
    fn outcome(&mut self, code: String, ty: &Ty) -> Got {
        if word(ty) == "unit" {
            put!(self, "{code};");
            return Got::nothing();
        }
        let code = self.own(Got::Own(code), &Ty::Any, ty);
        self.placed(code, ty)
    }
    fn join(&mut self, parts: &[Node]) -> Got {
        if let [x] = parts {
            let got = self.eval(x);
            let code = match x.ty {
                Ty::Text => return got,
                Ty::Int => format!("Str::number({})", got.code()),
                Ty::Real => format!("t::text_of({})", got.code()),
                Ty::Bool => format!(
                    "Str::from(if {} {{\"true\"}} else {{\"false\"}})",
                    got.code()
                ),
                _ => format!("Str::show(&*{})", self.value(&got, &x.ty)),
            };
            return Got::Own(self.named(code));
        }
        let all = self.look(parts, None);
        let text = |s: &Self, got: &Got, x: &Node| match &x.kind {
            Kind::Const(Value::String(t)) => format!("{:?}", t.as_str()),
            _ => s.lend(got, &x.ty, &Ty::Text),
        };
        if parts.iter().all(|x| x.ty == Ty::Text) {
            let plain = |x: &Node| !matches!(x.kind, Kind::Const(_));
            let texts: Vec<_> = all
                .iter()
                .zip(parts)
                .map(|(g, x)| text(self, g, x))
                .collect();
            let texts = texts.join(",");
            let code = match parts {
                [a, b] if plain(a) && plain(b) => format!("t::two({texts})"),
                _ => format!("Str::of(&[{texts}])"),
            };
            return Got::Own(self.named(code));
        }
        let name = self.new_name();
        put!(
            self,
            "let mut {name}=Str::with_room({});",
            self.room(&all, parts)
        );
        self.code += &self.added(&all, parts, &name);
        Got::Own(name)
    }
    /// About how many bytes the printed forms take.
    fn room(&self, all: &[Got], parts: &[Node]) -> String {
        let mut known = 0;
        let mut code = String::new();
        for (got, x) in all.iter().zip(parts) {
            match (&x.kind, &x.ty) {
                (Kind::Const(Value::String(s)), _) => known += s.len(),
                (_, Ty::Text) => code += &format!("{}.len()+", got.code()),
                _ => known += 8,
            }
        }
        format!("{code}{known}")
    }
    /// Code that adds the printed forms to a text.
    fn added(&self, all: &[Got], parts: &[Node], to: &str) -> String {
        let mut code = String::new();
        for (got, x) in all.iter().zip(parts) {
            let part = got.code();
            code += &match (&x.kind, &x.ty) {
                (Kind::Const(Value::String(s)), _) => {
                    format!("{to}.push_str({:?});", s.as_str())
                }
                (_, Ty::Text) => format!("{to}.push_str(&{part});"),
                (_, Ty::Int) => format!("{to}.push_int({part});"),
                (_, Ty::Real) => format!("t::add_real(&mut {to},{part});"),
                (_, Ty::Bool) => format!("t::add_bool(&mut {to},{part});"),
                (_, ty) => format!("t::add_shown(&mut {to},&*{});", self.value(got, ty)),
            }
        }
        code
    }
    /// A struct. The checks happen when all parts are there.
    fn make(&mut self, id: usize, args: &[Node], checks: &Checks) -> Got {
        let mut parts = vec![];
        for (x, t) in args.iter().zip(checks) {
            let code = self.kept(x, &Ty::Any);
            parts.push(match t {
                Some(_) => self.again(code),
                None => code,
            })
        }
        for (part, t) in parts.iter().zip(checks) {
            if let Some(t) = t {
                put!(self, "{part}.check({t:?})?;")
            }
        }
        self.needs.full.set(true);
        let mut row = vec![String::new(); parts.len()];
        for (part, place) in parts.into_iter().zip(&self.types.records[id].schema.places) {
            row[*place] = part
        }
        Got::Own(self.named(format!("t::record(&S{id},[{}])", row.join(","))))
    }
    /// A value that must have a type.
    fn checked(&mut self, t: &Rc<str>, a: &Node, ty: &Ty) -> Got {
        let got = self.eval(a);
        if a.ty != Ty::Any {
            let value = self.value(&got, &a.ty);
            put!(self, "{value}.check({t:?})?;");
            if Self::differs(&a.ty, ty) {
                let code = self.own(got, &a.ty, ty);
                return self.placed(code, ty);
            }
            return got;
        }
        let code = got.code().to_owned();
        if matches!(
            &**t,
            "Int" | "Float64" | "Bool" | "String" | "Array" | "Dict"
        ) {
            let found = self.named(format!("t::need_{}(&{code})?", word(ty)));
            match got {
                Got::Lent(_, root) if counted(ty) => return Got::Lent(found, root),
                _ if !counted(ty) => return Got::Number(found),
                _ => {}
            }
        } else {
            put!(self, "{code}.check({t:?})?;");
            if *ty == Ty::Any {
                return got;
            }
        }
        if let Got::Lent(_, root) = got
            && counted(ty)
        {
            let code = self.lend(&got, &Ty::Any, ty);
            return Got::Lent(self.named(code), root);
        }
        let code = self.own(got, &Ty::Any, ty);
        self.placed(code, ty)
    }
    /// The name of a value.
    fn placed(&mut self, code: String, ty: &Ty) -> Got {
        let name = self.named(code);
        if counted(ty) {
            Got::Own(name)
        } else {
            Got::Number(name)
        }
    }
    /// A value inside of another one. All keys on the way are added to the list, so that the
    /// code can find it again.
    fn find(&mut self, x: &Node, keys: &mut Option<Vec<String>>) -> Got {
        match &x.kind {
            Kind::Field(a, i) => {
                let Ty::Struct(id) = a.ty else {
                    return self.unknown();
                };
                let place = self.types.records[id].schema.places[*i];
                let got = self.find(a, keys);
                self.inside(
                    format!("t::part(&{},{place})", got.code()),
                    &x.ty,
                    got.root(),
                )
            }
            Kind::Element(p) => {
                let got = self.find(&p[0], keys);
                let got = self.stay(got, [&p[1]], None);
                let (list, root) = (got.code(), got.root());
                let mut i = self.number(&p[1]);
                if let Some(keys) = keys {
                    i = self.again(i);
                    keys.push(i.clone())
                }
                let what = word(&x.ty);
                match &x.ty {
                    Ty::Int | Ty::Real | Ty::Bool => {
                        Got::Number(self.named(format!("t::{what}_at(&{list},{i})?")))
                    }
                    Ty::Text => Got::Lent(self.named(format!("t::text_at(&{list},{i})?")), root),
                    Ty::Any => {
                        let place = self.new_name();
                        put!(self, "let mut {place}=Value::Unit;");
                        let code = format!("t::any_at(&{list},{i},&mut {place})?");
                        Got::Lent(self.named(code), root)
                    }
                    _ => self.inside(format!("t::value_at(&{list},{i})?"), &x.ty, root),
                }
            }
            Kind::Lookup(p, as_field) => {
                let got = self.find(&p[0], keys);
                let got = self.stay(got, [&p[1]], None);
                let changes = keys.is_some().then_some(got.root()).flatten();
                let key = self.letters(&p[1], [], changes);
                if let Some(keys) = keys {
                    keys.push(key.clone())
                }
                let code = format!("t::name_at(&{},{key},{as_field})?", got.code());
                self.inside(code, &x.ty, got.root())
            }
            _ => self.eval(x),
        }
    }
    /// What code for a `&Value` gives, when its type is known.
    fn inside(&mut self, code: String, ty: &Ty, root: Option<usize>) -> Got {
        let what = word(ty);
        match ty {
            Ty::Unit | Ty::Never => {
                put!(self, "{code};");
                Got::nothing()
            }
            Ty::Int | Ty::Real | Ty::Bool => Got::Number(self.named(format!("t::{what}({code})"))),
            Ty::Any => Got::Lent(self.named(code), root),
            _ => Got::Lent(self.named(format!("t::as_{what}({code})")), root),
        }
    }
    /// The keys of a place from which a value is taken, after it was looked at if not all of
    /// them are there yet.
    fn keys(&mut self, place: &Node) -> Vec<String> {
        if !is_simple(place) {
            let mut keys = Some(vec![]);
            self.find(place, &mut keys);
            return keys.unwrap_or_default();
        }
        let var = root(place);
        let mut all = vec![];
        for key in moves::keys(place) {
            all.push(if key.ty == Ty::Text {
                self.letters(key, [], Some(var))
            } else {
                self.number(key)
            })
        }
        all
    }
    /// The name of a value that nobody needs in its old place any more.
    fn taken(&mut self, place: &Node, keys: &mut Vec<String>) -> String {
        let code = self.spot_taken(place, keys);
        self.named(code)
    }
    fn spot_taken(&mut self, place: &Node, keys: &mut Vec<String>) -> String {
        if let Kind::Var(v) = place.kind {
            return format!("v{v}");
        }
        keys.reverse();
        let code = format!("{}.take()", self.spot(place, keys));
        self.own(Got::Own(code), &Ty::Any, &place.ty)
    }
    fn spot(&self, place: &Node, keys: &mut Vec<String>) -> String {
        let mut from = |x: &Node, first: &str, next: &str| match x.kind {
            Kind::Var(v) => format!("t::Spot::{first}(&mut v{v},"),
            _ => format!("{}.{next}(", self.spot(x, keys)),
        };
        match &place.kind {
            Kind::Field(a, i) => {
                let Ty::Struct(id) = a.ty else {
                    unreachable!("only structs have fields")
                };
                let place = self.types.records[id].schema.places[*i];
                format!("{}{place})", from(a, "in_record", "field"))
            }
            Kind::Element(p) => {
                let from = from(&p[0], "in_list", "at");
                format!("{from}{})?", keys.pop().unwrap_or_default())
            }
            Kind::Lookup(p, as_field) => {
                let from = from(&p[0], "in_dict", "name");
                let key = keys.pop().unwrap_or_default();
                format!("{from}{key},{as_field})?")
            }
            _ => unreachable!("{place:?} is no place"),
        }
    }
    /// Finds all that a function needs to change a value, and gives the code that does it for
    /// a place like `&mut v1`. `var` is the variable of the place.
    fn change(
        &mut self,
        f: &str,
        old: &Ty,
        rest: &[Node],
        new: &Ty,
        var: Option<usize>,
    ) -> Box<dyn Fn(&str) -> String> {
        // Numbers go right into arrays that hold nothing else.
        let elem = match new {
            Ty::List(t) if !counted(t) && word(t) != "unit" => &**t,
            _ => &Ty::Any,
        };
        let how = match elem {
            Ty::Any => String::new(),
            t => format!("_{}", word(t)),
        };
        match (f, old, rest) {
            ("push", Ty::List(_), [x]) => {
                let x = self.kept(x, elem);
                Box::new(move |to| format!("t::push{how}({to},{x});"))
            }
            ("set_at", Ty::List(_), [i, x]) if i.ty == Ty::Int => {
                let i = self.number(i);
                let x = self.kept(x, elem);
                Box::new(move |to| format!("t::set{how}({to},{i},{x})?;"))
            }
            ("put", Ty::Dict(_), [k, x]) if k.ty == Ty::Text => {
                let key = self.letters(k, [x], var);
                let name = match &k.kind {
                    Kind::Const(Value::String(s)) => {
                        format!("{}.clone()", self.name(&crate::parser::shared(s)))
                    }
                    _ => format!("t::name({key})"),
                };
                let x = self.kept(x, &Ty::Any);
                Box::new(move |to| format!("t::put({to},{key},{x},||{name});"))
            }
            ("slice", Ty::List(_), [a, b]) => {
                let (a, b) = (self.number(a), self.number(b));
                self.needs.text.set(true);
                Box::new(move |to| format!("text::cut({to},{a},{b})?;"))
            }
            ("+", Ty::Text, parts) => {
                let all = self.look(parts, var);
                let room = self.room(&all, parts);
                let code = self.added(&all, parts, "to");
                Box::new(move |to| {
                    format!("t::longer({to},{room});{{let to:&mut Str={to};{code}}}")
                })
            }
            _ => {
                let all: Vec<_> = rest.iter().map(|x| self.kept(x, &Ty::Any)).collect();
                let (f, all) = (f.to_owned(), all.join(","));
                let word = word(old);
                Box::new(move |to| format!("t::update_{word}({to},{f:?},&[{all}])?;"))
            }
        }
    }
    /// Another function of the program. It looks at its arguments until it ends. Those that
    /// it takes go there last.
    fn call(&mut self, u: usize, args: &[Node], checks: &Checks) -> Got {
        let unit = &self.units[u].unit;
        let others = |i: usize| {
            let all = args.iter().enumerate();
            all.filter(move |(j, _)| *j != i).map(|(_, x)| x)
        };
        let mut all = vec![];
        for (i, x) in args.iter().enumerate() {
            let Kind::Take(place) = &x.kind else {
                let got = self.eval(x);
                all.push((self.stay(got, others(i), None), None));
                continue;
            };
            let v = root(place);
            if let Kind::Var(_) = place.kind {
                all.push((Got::Lent(format!("v{v}"), None), Some(vec![])))
            } else if is_simple(place) && !args[i + 1..].iter().any(|x| moves::mentions(x, v)) {
                all.push((self.eval(x), None))
            } else {
                let mut keys = Some(vec![]);
                let got = self.find(place, &mut keys);
                all.push((got, keys))
            }
        }
        put!(self, "if depth>=128{{return Err(t::deep());}}");
        for (((got, _), x), t) in all.iter().zip(args).zip(checks) {
            if let Some(t) = t {
                let value = self.value(got, &x.ty);
                put!(self, "{value}.check({t:?})?;")
            }
        }
        let mut code = format!("u{u}(vm,depth+1");
        for (i, ((got, keys), x)) in all.into_iter().zip(args).enumerate() {
            let to = &unit.args[i];
            code += ",";
            code += &match (&x.kind, keys) {
                (Kind::Take(place), Some(mut keys)) => {
                    let value = self.spot_taken(place, &mut keys);
                    self.own(Got::Own(value), &x.ty, to)
                }
                _ if counted(to) && !unit.takes[i] => self.lend(&got, &x.ty, to),
                _ => self.own(got, &x.ty, to),
            }
        }
        code += ")?";
        if word(&unit.result) == "unit" {
            put!(self, "{code};");
            return Got::nothing();
        }
        self.placed(code, &unit.result)
    }
    /// A built-in function that calls one of the program.
    fn caller(&mut self, f: &str, inputs: &[Node], call: &Node, ty: &Ty) -> Got {
        self.needs.full.set(true);
        let mut all = vec![];
        for x in inputs {
            let to = if x.ty == Ty::Int { &Ty::Int } else { &Ty::Any };
            all.push(self.kept(x, to))
        }
        let head = match (f, all.as_slice()) {
            ("parallel_map", [a, z]) => {
                if call.ty != Ty::Int {
                    return self.unknown();
                }
                let name = self.new_name();
                put!(
                    self,
                    "let {name}=t::to_list(parallel::map({a},{z},vm.workers,||{{\
                     let mut own=Vm::default();move|g0|{{let (vm,depth)=(&mut own,0usize);\
                     (||->t::Q<i64>{{Ok("
                );
                self.block(call, &Ty::Int);
                put!(self, ")}})().map_err(String::from)}}}})?);");
                return Got::Own(name);
            }
            ("serve", [port]) => format!("web::serve({port},None"),
            ("serve_n", [port, count]) => format!("web::serve({port},Some({count})"),
            ("window", [config]) => format!("ui::run({config},None"),
            ("window_test", [config, events]) => format!("ui::run({config},Some({events})"),
            _ => return self.unknown(),
        };
        self.needs.data.set(true);
        // The page of a window comes from the same server.
        self.needs.web.set(true);
        if f.starts_with("window") {
            self.needs.ui.set(true)
        }
        let name = self.new_name();
        put!(
            self,
            "let {name}={head},|g0|{{(||->t::Q<Value>{{let g0=t::to_dict(g0);Ok("
        );
        self.block(call, &Ty::Any);
        put!(self, ")}})().map_err(String::from)}})?;");
        if word(ty) == "unit" {
            return Got::nothing();
        }
        Got::Own(name)
    }
}

// Statements.
impl<'a> Writer<'a> {
    fn steps(&mut self, steps: &[Step]) {
        for (_, act) in steps {
            self.act(act);
            // Nothing after this runs.
            let ended = match act {
                Act::Return(_) | Act::Break | Act::Continue => true,
                Act::Eval(x) | Act::Let(_, x) => x.ty == Ty::Never,
                _ => false,
            };
            if ended {
                break;
            }
        }
    }
    fn act(&mut self, act: &Act) {
        match act {
            Act::Let(v, x) => {
                let ty = &self.vars[*v].ty;
                put!(self, "let mut v{v}:{}=", self.rust(ty));
                self.block(x, ty);
                put!(self, ";\n")
            }
            Act::Assign(v, x) => {
                // `x = slice(x, ...)` changes the variable itself.
                if let Kind::Changed(f, a, rest) = &x.kind
                    && let Kind::Take(place) = &a.kind
                    && matches!(place.kind, Kind::Var(from) if from == *v)
                {
                    return self.changed(*v, f, rest, &x.ty);
                }
                put!(self, "v{v}=");
                self.block(x, &self.vars[*v].ty);
                put!(self, ";\n")
            }
            Act::AssignAny(v, x) => {
                put!(self, "{{");
                let x = self.kept(x, &Ty::Any);
                put!(self, "t::assign(&mut v{v},{x})?;}}\n")
            }
            Act::Push(v, x) => self.changed(*v, "push", std::slice::from_ref(x), self.ty(*v)),
            Act::SetAt(v, i, x) => self.changed(*v, "set_at", &[i.clone(), x.clone()], self.ty(*v)),
            Act::Put(v, k, x) => self.changed(*v, "put", &[k.clone(), x.clone()], self.ty(*v)),
            Act::Append(v, parts) => {
                put!(self, "{{");
                let all = self.look(parts, Some(*v));
                self.code += &self.added(&all, parts, &format!("v{v}"));
                put!(self, "}}\n")
            }
            Act::Update(v, op, args) => {
                put!(self, "{{");
                let all = self.look(args, Some(*v));
                let inputs = self.values(&all, args);
                let ty = self.ty(*v);
                if counted(ty) {
                    let word = word(ty);
                    put!(self, "t::update_{word}(&mut v{v},{op:?},{inputs})?;}}\n")
                } else {
                    // It always fails, with an error about the value.
                    let x = self.own(Got::Number(format!("v{v}")), ty, &Ty::Any);
                    put!(self, "t::update_any(&mut {x},{op:?},{inputs})?;}}\n")
                }
            }
            Act::If(c, a, b) => {
                put!(self, "if ");
                self.block(c, &Ty::Bool);
                put!(self, "{{\n");
                self.steps(a);
                put!(self, "}}");
                if !b.is_empty() {
                    put!(self, "else{{\n");
                    self.steps(b);
                    put!(self, "}}")
                }
                put!(self, "\n")
            }
            Act::While(c, b) => {
                put!(self, "while ");
                self.block(c, &Ty::Bool);
                put!(self, "{{\n");
                self.steps(b);
                put!(self, "}}\n")
            }
            Act::For(v, a, z, b) => {
                put!(self, "{{");
                let (a, z) = (self.number(a), self.number(z));
                put!(self, "for v{v} in {a}..{z}{{\n");
                self.steps(b);
                put!(self, "}}}}\n")
            }
            Act::Each(v, list, _, b) => self.each(*v, list, b),
            Act::Rows(v, path, b) => {
                self.needs.data.set(true);
                self.rust(&Ty::Any);
                put!(self, "{{");
                let path = match path {
                    Some(x) => self.kept(x, &Ty::Any),
                    None => return self.understood = false,
                };
                put!(self, "for r{v} in data::rows({path})?{{");
                put!(self, "let mut v{v}=t::to_list(r{v}?);\n");
                self.steps(b);
                put!(self, "}}}}\n")
            }
            Act::Return(x) => {
                put!(self, "return Ok(");
                self.block(x, self.result);
                put!(self, ");\n")
            }
            Act::Break => put!(self, "break;\n"),
            Act::Continue => put!(self, "continue;\n"),
            Act::Eval(x) => {
                put!(self, "{{");
                self.eval(x);
                put!(self, "}}\n")
            }
        }
    }
    fn ty(&self, v: usize) -> &'a Ty {
        &self.vars[v].ty
    }
    /// A function that changes the value of a variable.
    fn changed(&mut self, v: usize, f: &str, rest: &[Node], new: &Ty) {
        put!(self, "{{");
        let code = self.change(f, self.ty(v), rest, new, Some(v));
        self.code += &code(&format!("&mut v{v}"));
        put!(self, "}}\n")
    }
    fn each(&mut self, v: usize, list: &Node, b: &[Step]) {
        put!(self, "{{");
        let got = self.eval(list);
        // The array stays as it is during the loop, also when the variable changes.
        let code = self.own(got, &list.ty, &list.ty);
        put!(self, "let l{v}={code};");
        let elem = match &list.ty {
            Ty::List(t) => (**t).clone(),
            _ => Ty::Never,
        };
        if elem == Ty::Never {
            put!(self, "}}\n");
            return;
        }
        let what = word(&elem);
        match elem {
            Ty::Int | Ty::Real | Ty::Bool => {
                put!(self, "for v{v} in t::{what}s(&l{v}).iter().copied(){{\n")
            }
            _ => {
                put!(self, "for i{v} in 0..l{v}.len() as i64{{");
                match elem {
                    Ty::Unit => {}
                    Ty::Text => put!(self, "let v{v}=t::text_at(&l{v},i{v})?;"),
                    Ty::Any => {
                        put!(self, "let mut s{v}=Value::Unit;");
                        put!(self, "let v{v}=t::any_at(&l{v},i{v},&mut s{v})?;")
                    }
                    _ => put!(self, "let v{v}=t::as_{what}(t::value_at(&l{v},i{v})?);"),
                }
                put!(self, "\n")
            }
        }
        self.steps(b);
        put!(self, "}}}}\n")
    }
}
