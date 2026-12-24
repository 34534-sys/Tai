// Number loops of `tai build --native`, written out from the plans that `tai run` uses, so
// that both do the same arithmetic. What a plan takes for granted and the compiler cannot
// know becomes a condition in the program, with the ordinary code for when it is false.
use super::*;
use crate::ir::{Functions, Init, Inst, Kind, Lookup, Math, Number, Op, Over, Plan, Reg, Test};

/// How a compiled program holds a variable.
pub struct Held<'a> {
    pub slot: usize,
    /// Empty when unknown.
    pub ty: &'a str,
    pub mutable: bool,
    /// A list of integers that never changes, held without a Value around it.
    pub packed: bool,
}
type Holder<'a> = dyn Fn(&str) -> Option<Held<'a>> + 'a;
/// What a loop goes through, with the kind of the array when it is known.
#[derive(Clone, Copy)]
pub enum Through<'a> {
    Range,
    Array(Option<Kind>),
    While(&'a Expr),
}
// Each guess doubles the plans, and every plan is more code to compile.
const MOST_GUESSES: usize = 3;
const MOST_PLANS: usize = 4;
const MOST_OPERATIONS: usize = 2000;
// Every target is a block around the code before it.
const MOST_TARGETS: usize = 200;
// How far a parameter is followed to see whether it is an array.
const MOST_FOLLOWED: usize = 3;

/// The plans that fit a loop. A type the compiler does not know is tried as Int and as
/// Float64, and the program takes the plan that is right for the values it has.
pub fn plans(
    input: &str,
    through: Through,
    body: &Block,
    functions: &Functions,
    held: &Holder,
) -> Vec<Plan> {
    let mut uses = Uses {
        functions,
        found: vec![],
        followed: 0,
    };
    if let Through::While(c) = through {
        uses.expr(c)
    }
    uses.block(body);
    let mut guesses = uses.found;
    guesses.retain_mut(|(n, list)| match held(n) {
        Some(h) if h.packed => false,
        Some(h) if h.ty == "Array" => {
            *list = true;
            true
        }
        Some(h) => h.ty.is_empty(),
        None => false,
    });
    // The elements of an array of unknown kind are one more guess, the first.
    let source = usize::from(matches!(through, Through::Array(None)));
    let count = (source + guesses.len()).min(MOST_GUESSES);
    let mut plans: Vec<Plan> = vec![];
    for choice in 0..1u32 << count {
        // Whatever is beyond the last guess goes with it.
        let kind = |i: usize| match choice >> i.min(count.saturating_sub(1)) & 1 {
            0 => Kind::Int,
            _ => Kind::Float,
        };
        let over = match through {
            Through::Range => Over::Range,
            Through::While(c) => Over::While(c),
            Through::Array(known) => Over::List(known.unwrap_or_else(|| kind(0))),
        };
        let types = |n: &str| {
            let h = held(n)?;
            let guess = guesses.iter().position(|g| g.0 == n);
            let ty = if let Some(i) = guess {
                let kind = kind(source + i);
                if guesses[i].1 { kind.list() } else { kind.ty() }
            } else if h.packed {
                Kind::Int.list()
            } else {
                let known = [Kind::Int, Kind::Float, Kind::Bool].map(|k| [k.ty(), k.list()]);
                let known = known.as_flattened().iter().find(|t| **t == h.ty);
                known.copied().unwrap_or("other")
            };
            Some((ty, h.mutable))
        };
        let lookup = Lookup {
            types: &types,
            functions: Some(functions),
        };
        let size = plans.iter().map(|p| p.ops.len()).sum::<usize>();
        // Loops inside get plans of their own, and the code around them is compiled anyway.
        if let Some(plan) = Plan::over(input, over, body, true, &lookup)
            && !plan.looped
            && plan.answer.is_none()
            && plan.random.is_none()
            && targets(&plan).len() <= MOST_TARGETS
            && size + plan.ops.len() <= MOST_OPERATIONS
        {
            plans.push(plan)
        }
        if plans.len() == MOST_PLANS {
            break;
        }
    }
    plans
}

/// The variables that code names, and whether it uses them as arrays.
struct Uses<'a> {
    functions: &'a Functions,
    found: Vec<(String, bool)>,
    followed: usize,
}
impl Uses<'_> {
    fn name(&mut self, n: &str, list: bool) {
        match self.found.iter_mut().find(|f| f.0 == n) {
            Some(f) => f.1 |= list,
            None => self.found.push((n.into(), list)),
        }
    }
    fn argument(&mut self, e: &Expr, list: bool) {
        match e {
            Expr::Name(n) => self.name(n, list),
            _ => self.expr(e),
        }
    }
    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Name(n) => self.name(n, false),
            Expr::Index(a, i) => {
                self.argument(a, true);
                self.expr(i)
            }
            Expr::Call(f, args) => {
                for (i, e) in args.iter().enumerate() {
                    let list = if self.functions.contains_key(&**f) {
                        self.parameter(f, i)
                    } else {
                        i == 0 && matches!(&**f, "len" | "set_at")
                    };
                    self.argument(e, list)
                }
            }
            Expr::Not(a) => self.expr(a),
            Expr::Binary(_, a, b) => {
                self.expr(a);
                self.expr(b)
            }
            // No plan has any of these.
            Expr::Lit(_) | Expr::Field(..) | Expr::Array(_) | Expr::Dict(_) => {}
        }
    }
    fn block(&mut self, body: &Block) {
        for (_, s) in body {
            match s {
                Stmt::Bind(n, _, _, e) | Stmt::Set(n, e) => {
                    self.name(n, false);
                    self.expr(e)
                }
                Stmt::If(c, yes, no) => {
                    self.expr(c);
                    self.block(yes);
                    self.block(no)
                }
                Stmt::Return(e) => self.expr(e),
                // No plan here has loops inside.
                _ => {}
            }
        }
    }
    /// Whether a function uses its parameter as an array.
    fn parameter(&self, f: &str, i: usize) -> bool {
        let f = &self.functions[f];
        let Some((n, ty)) = f.0.get(i) else {
            return false;
        };
        if !ty.is_empty() || self.followed == MOST_FOLLOWED {
            return collection(ty).0 == "Array";
        }
        let mut inside = Uses {
            functions: self.functions,
            found: vec![],
            followed: self.followed + 1,
        };
        inside.block(&f.2);
        inside.found.iter().any(|(k, list)| **n == **k && *list)
    }
}

/// Where the jumps of a plan go, in order.
fn targets(plan: &Plan) -> Vec<usize> {
    let mut all: Vec<_> = plan
        .ops
        .iter()
        .filter_map(|op| match op {
            Inst::Jump(to) | Inst::Branch { to, .. } => Some(*to),
            _ => None,
        })
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}
/// A plan as Rust. The first text is the condition for using it, empty when it always
/// fits. The second goes through `range` or `items`, which come from the code around it.
pub fn emit(plan: &Plan, through: Through, held: &Holder, outermost: bool) -> (String, String) {
    let mut needs = vec![];
    let mut code = String::new();
    let mut save = String::new();
    if plan.nested > 0 && !outermost {
        // Written-out calls would not notice that they are too deep.
        needs.push(format!("depth+{}<=128", plan.nested))
    }
    for (n, r) in &plan.captures {
        let h = held(n).expect("plans only name known variables");
        let (i, kind) = (h.slot, plan.slots[*r].kind);
        let wrap = match kind {
            Kind::Int => "Int",
            Kind::Float => "F64",
            Kind::Bool => "Bool",
        };
        // Registers hold a Bool as 0 or 1.
        let (from, to) = match kind {
            Kind::Bool => (" as i64", "!=0"),
            Kind::Int | Kind::Float => ("", ""),
        };
        let whole = kind == Kind::Int && h.ty == "Int";
        code.push_str(&if whole {
            format!("let mut r{r}=v{i};")
        } else if h.ty.is_empty() {
            needs.push(format!("let Value::{wrap}(x{r})=&v{i}"));
            format!("let mut r{r}=*x{r}{from};")
        } else {
            format!(
                "let mut r{r}=match &v{i}{{Value::{wrap}(x)=>*x{from},x=>return Err(format!(\"expected {}, got {{}}\",x.ty()))}};",
                kind.ty()
            )
        });
        if plan.writes.contains(r) {
            save.push_str(&if whole {
                format!("v{i}=r{r};")
            } else {
                format!("v{i}=Value::{wrap}(r{r}{to});")
            })
        }
    }
    // Arrays to write come last, because asking for one may copy it.
    for written in [false, true] {
        for (k, a) in plan.arrays.iter().enumerate() {
            if a.written != written {
                continue;
            }
            let store = match a.kind {
                Kind::Int => "Int",
                Kind::Float => "Real",
                Kind::Bool => unreachable!("no array stores Bools as numbers"),
            };
            let place = a.name.as_ref().map(|n| held(n).expect("a known array"));
            needs.push(match place {
                None => format!("let Buffer::{store}(a{k})=&*items"),
                Some(h) if h.packed => format!("let Buffer::{store}(a{k})=&*v{}", h.slot),
                Some(h) if written => format!(
                    "let Value::Array(b{k})=&mut v{}&&matches!(**b{k},Buffer::{store}(_))&&let Buffer::{store}(a{k})=Rc::make_mut(b{k})",
                    h.slot
                ),
                Some(h) => format!(
                    "let Value::Array(b{k})=&v{}&&let Buffer::{store}(a{k})=&**b{k}",
                    h.slot
                ),
            });
            code.push_str(&format!(
                "let a{k}={};",
                if written {
                    format!("a{k}.as_mut_slice()")
                } else {
                    format!("a{k}.as_slice()")
                }
            ))
        }
    }
    for (r, s) in plan.slots.iter().enumerate() {
        if let Init::Constant(x) = s.init {
            let x = match x {
                Number::I(x) => format!("{x}i64"),
                Number::F(x) => format!("f64::from_bits({})", x.to_bits()),
            };
            code.push_str(&format!("let r{r}={x};"))
        }
    }
    code.push_str(match through {
        Through::Range => "'rounds:for r0 in range{",
        Through::Array(_) => "'rounds:for r0 in 0..a0.len() as i64{",
        Through::While(_) => "'rounds:loop{",
    });
    code.push_str(&round(plan));
    code.push('}');
    code.push_str(&save);
    (needs.join("&&"), code)
}
/// One round. Jumps only go forward, so each target ends a block that starts with the round.
fn round(plan: &Plan) -> String {
    let mut code = String::new();
    let mut made: Vec<Reg> = vec![];
    for op in &plan.ops {
        if let Some(d) = op.target()
            && matches!(plan.slots[d].init, Init::Temp)
            && !made.contains(&d)
        {
            made.push(d)
        }
    }
    for d in made {
        code.push_str(&format!(
            "let mut r{d}=0{};",
            match plan.slots[d].kind {
                Kind::Int | Kind::Bool => "i64",
                Kind::Float => "f64",
            }
        ))
    }
    let targets = targets(plan);
    for to in targets.iter().rev() {
        code.push_str(&format!("'to{to}:{{"))
    }
    for (at, &op) in plan.ops.iter().enumerate() {
        if targets.binary_search(&at).is_ok() {
            code.push('}')
        }
        code.push_str(&match op {
            Inst::Copy(d, x) => format!("r{d}=r{x};"),
            Inst::Calc(d, op, a, b) => format!("r{d}={};", calc(op, plan.slots[d].kind, a, b)),
            Inst::Jump(to) => format!("break 'to{to};"),
            Inst::Branch {
                test,
                a,
                b,
                when,
                to,
            } => {
                let test = match test {
                    Test::Less => "<",
                    Test::LessEqual => "<=",
                    Test::Greater => ">",
                    Test::GreaterEqual => ">=",
                    Test::Equal => "==",
                    Test::NotEqual => "!=",
                };
                // Not the opposite test, which would be wrong for NaN.
                let not = if when { "" } else { "!" };
                format!("if {not}(r{a}{test}r{b}){{break 'to{to}}}")
            }
            Inst::Stop => "break 'rounds;".into(),
            // A negative index becomes a huge one, as in the interpreter.
            Inst::Load(d, a, i) => {
                format!("r{d}=*a{a}.get(r{i} as usize).ok_or(\"index out of bounds\")?;")
            }
            Inst::Length(d, a) => format!("r{d}=a{a}.len() as i64;"),
            Inst::Math(d, f, x) => {
                let f = match f {
                    Math::Real => "",
                    Math::Abs => ".abs()",
                    Math::Sqrt => ".sqrt()",
                    Math::Sin => ".sin()",
                    Math::Cos => ".cos()",
                    Math::Exp => ".exp()",
                    Math::Log => ".ln()",
                };
                format!("r{d}=(r{x} as f64){f};")
            }
            Inst::Store(a, i, x) => {
                format!("*a{a}.get_mut(r{i} as usize).ok_or(\"index out of bounds\")?=r{x};")
            }
            Inst::Power(d, x, y) => format!("r{d}=(r{x} as f64).powf(r{y} as f64);"),
            Inst::Whole(d, x, nearest) => format!(
                "r{d}={{let x=r{x}.{}();if (-9223372036854775808.0..9223372036854775808.0).contains(&x){{x as i64}}else{{return Err(if x.is_finite(){{\"integer overflow\"}}else{{\"expected a finite number\"}}.into())}}}};",
                if nearest { "round" } else { "trunc" }
            ),
            Inst::Next(_) | Inst::Random(..) | Inst::Call(..) | Inst::Return(_) => {
                unreachable!("`plans` leaves these to the ordinary code")
            }
        })
    }
    if targets.last() == Some(&plan.ops.len()) {
        code.push('}')
    }
    code
}
fn calc(op: Op, kind: Kind, a: Reg, b: Reg) -> String {
    let (symbol, method) = match op {
        Op::Add => ("+", "checked_add"),
        Op::Sub => ("-", "checked_sub"),
        Op::Mul => ("*", "checked_mul"),
        Op::Div => ("/", "checked_div"),
        Op::Rem => ("%", "checked_rem"),
    };
    let result = match kind {
        Kind::Int | Kind::Bool => format!("r{a}.{method}(r{b}).ok_or(\"integer overflow\")?"),
        Kind::Float => format!("r{a}{symbol}r{b}"),
    };
    if !matches!(op, Op::Div | Op::Rem) {
        return result;
    }
    let zero = match kind {
        Kind::Int | Kind::Bool => "0",
        Kind::Float => "0.0",
    };
    format!("{{if r{b}=={zero}{{return Err(\"division by zero\".into())}}{result}}}")
}
