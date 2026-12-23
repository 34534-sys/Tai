// Typed register IR for numeric for bodies. Both backends use the same plan. No
// observable effects are admitted into a plan: a call is allowed only when the body of
// the function can be written out in its place. Jumps only go forward, so every round ends.
use super::*;
type Reg = usize;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Int,
    Float,
}
impl Kind {
    pub fn of(ty: &str) -> Option<Self> {
        match ty {
            "Int" => Some(Self::Int),
            "Float64" => Some(Self::Float),
            _ => None,
        }
    }
    /// What the numbers in an array are, when it stores plain numbers.
    pub fn stored(b: &Buffer) -> Option<Self> {
        match b {
            Buffer::Int(_) => Some(Self::Int),
            Buffer::Real(_) => Some(Self::Float),
            _ => None,
        }
    }
    fn list(self) -> &'static str {
        match self {
            Self::Int => "Array<Int>",
            Self::Float => "Array<Float64>",
        }
    }
    fn ty(self) -> &'static str {
        match self {
            Self::Int => "Int",
            Self::Float => "Float64",
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Number {
    I(i64),
    F(f64),
}
impl Number {
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Int(x) => Some(Self::I(*x)),
            Value::F64(x) => Some(Self::F(*x)),
            _ => None,
        }
    }
    fn kind(self) -> Kind {
        match self {
            Self::I(_) => Kind::Int,
            Self::F(_) => Kind::Float,
        }
    }
    fn as_value(self) -> Value {
        match self {
            Self::I(x) => Value::Int(x),
            Self::F(x) => Value::F64(x),
        }
    }
    fn rust(self) -> String {
        match self {
            Self::I(x) => format!("{x}i64"),
            Self::F(x) => format!("f64::from_bits({})", x.to_bits()),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}
impl Op {
    fn parse(op: &str) -> Option<Self> {
        Some(match op {
            "+" => Self::Add,
            "-" => Self::Sub,
            "*" => Self::Mul,
            "/" => Self::Div,
            "%" => Self::Rem,
            _ => return None,
        })
    }
    fn eval(self, x: Number, y: Number) -> Option<Number> {
        use Number::*;
        match (x, y) {
            (I(a), I(b)) => match self {
                Self::Add => a.checked_add(b),
                Self::Sub => a.checked_sub(b),
                Self::Mul => a.checked_mul(b),
                Self::Div => a.checked_div(b),
                Self::Rem => a.checked_rem(b),
            }
            .map(I),
            (F(a), F(b)) => Some(F(match self {
                Self::Add => a + b,
                Self::Sub => a - b,
                Self::Mul => a * b,
                Self::Div | Self::Rem if b == 0. => return None,
                Self::Div => a / b,
                Self::Rem => a % b,
            })),
            _ => None,
        }
    }
    fn rust(self, k: Kind, a: Reg, b: Reg) -> String {
        let (symbol, method) = match self {
            Self::Add => ("+", "checked_add"),
            Self::Sub => ("-", "checked_sub"),
            Self::Mul => ("*", "checked_mul"),
            Self::Div => ("/", "checked_div"),
            Self::Rem => ("%", "checked_rem"),
        };
        let guard = if matches!(self, Self::Div | Self::Rem) {
            let zero = if k == Kind::Int { "0" } else { "0.0" };
            format!("if r{b}=={zero}{{return Err(\"division by zero\".into())}}")
        } else {
            String::new()
        };
        let expr = if k == Kind::Int {
            format!("r{a}.{method}(r{b}).ok_or(\"integer overflow\")?")
        } else {
            format!("r{a}{symbol}r{b}")
        };
        format!("{{{guard}{expr}}}")
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Test {
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
}
impl Test {
    fn parse(op: &str) -> Option<Self> {
        Some(match op {
            "<" => Self::Less,
            "<=" => Self::LessEqual,
            ">" => Self::Greater,
            ">=" => Self::GreaterEqual,
            "==" => Self::Equal,
            "!=" => Self::NotEqual,
            _ => return None,
        })
    }
    fn holds(self, x: Number, y: Number) -> bool {
        fn test<T: PartialOrd>(t: Test, x: T, y: T) -> bool {
            match t {
                Test::Less => x < y,
                Test::LessEqual => x <= y,
                Test::Greater => x > y,
                Test::GreaterEqual => x >= y,
                Test::Equal => x == y,
                Test::NotEqual => x != y,
            }
        }
        match (x, y) {
            (Number::I(x), Number::I(y)) => test(self, x, y),
            (Number::F(x), Number::F(y)) => test(self, x, y),
            _ => unreachable!("Plan::pair gives both sides one kind"),
        }
    }
}
/// Built-in functions from one number to Float64. None of them can fail.
#[derive(Clone, Copy, Debug)]
pub enum Math {
    /// Also how an Int beside a Float64 is converted.
    Real,
    Abs,
    Sqrt,
    Sin,
    Cos,
    Exp,
    Log,
}
impl Math {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "f64" => Self::Real,
            "abs" => Self::Abs,
            "sqrt" => Self::Sqrt,
            "sin" => Self::Sin,
            "cos" => Self::Cos,
            "exp" => Self::Exp,
            "log" => Self::Log,
            _ => return None,
        })
    }
    pub fn eval(self, x: f64) -> f64 {
        match self {
            Self::Real => x,
            Self::Abs => x.abs(),
            Self::Sqrt => x.sqrt(),
            Self::Sin => x.sin(),
            Self::Cos => x.cos(),
            Self::Exp => x.exp(),
            Self::Log => x.ln(),
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub enum Inst {
    Copy(Reg, Reg),
    Calc(Reg, Op, Reg, Reg),
    /// Go to an instruction. The number of instructions means the next round.
    Jump(usize),
    /// Go there when the comparison gives `when`. Not the same as testing the opposite,
    /// because every comparison with NaN except != is false.
    Branch {
        test: Test,
        a: Reg,
        b: Reg,
        when: bool,
        to: usize,
    },
    /// Leave the loop.
    Stop,
    /// Element of an array. Outside its bounds is an error.
    Load(Reg, usize, Reg),
    Length(Reg, usize),
    /// The argument may be an Int or a Float64.
    Math(Reg, Math, Reg),
    /// Array, index and value of `xs = set_at(xs, i, v)`.
    Store(usize, Reg, Reg),
}
#[derive(Clone, Copy)]
pub enum Init {
    Counter,
    Outer,
    Temp,
    Constant(Number),
}
pub struct Slot {
    pub kind: Kind,
    pub init: Init,
    mutable: bool,
}
/// An array. Its length cannot change during the loop.
pub struct List {
    /// None: the array that `for x in xs` goes through.
    pub name: Option<String>,
    pub kind: Kind,
    pub written: bool,
}
/// An array while the interpreter for plans runs.
enum Open<'a> {
    Read(&'a Buffer),
    Written(Rc<Buffer>),
}
#[derive(Default)]
pub struct Plan {
    pub names: HashMap<String, Reg>,
    pub slots: Vec<Slot>,
    pub ops: Vec<Inst>,
    pub captures: Vec<(String, Reg)>,
    pub writes: Vec<Reg>,
    /// Names bound inside the body. They must stay unknown outside it.
    locals: Vec<String>,
    pub arrays: Vec<List>,
    /// Allows jumps, and an Int constant beside a Float64.
    full: bool,
    pub jumps: bool,
    /// Functions being written out, innermost last.
    calls: Vec<Inline>,
    /// Most calls inside each other. The interpreter limits them.
    nested: usize,
    /// Expressions read so far.
    size: usize,
}
// A function that calls another twice, which calls another twice and so on, would grow
// without end.
const MOST_EXPRESSIONS: usize = 4000;
const MOST_NESTED: usize = 16;
/// A call whose function is written out in place of the call.
struct Inline {
    function: String,
    /// Parameters that are arrays.
    arrays: HashMap<String, usize>,
    answer: Answer,
    /// Jumps from `return` to the code after the call.
    ends: Holes,
}
enum Answer {
    /// Where the returned number goes, known from the first `return` on.
    Number(Option<Reg>),
    /// Used as a condition: the jumps made when it gives the value.
    Test(bool, Holes),
}
/// Whether every way through the block ends in `return`.
fn returns(body: &Block) -> bool {
    match body.last() {
        Some((_, Stmt::Return(_))) => true,
        Some((_, Stmt::If(_, yes, no))) => returns(yes) && returns(no),
        _ => false,
    }
}
// Jumps whose target is not known yet.
type Holes = Vec<usize>;
/// What a loop goes through.
#[derive(Clone, Copy)]
pub enum Over<'a> {
    Range,
    Array(&'a Buffer),
    While(&'a Expr),
}
impl<'a> Over<'a> {
    pub fn array(self) -> Option<&'a Buffer> {
        match self {
            Self::Array(b) => Some(b),
            _ => None,
        }
    }
}
/// How a run of a plan ended, when nothing failed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End {
    /// Every round of the range ran.
    Rounds,
    /// `break`, or the condition of `while` became false.
    Stopped,
}
/// What happened to a loop.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ran {
    Done(End),
    /// Rounds before this one are complete, and nothing of this one or later ones has
    /// happened. It must run one statement at a time, to report what is wrong.
    Until(i64),
}
type Types<'a> = dyn Fn(&str) -> Option<(&'static str, bool)> + 'a;
type Functions = HashMap<String, Rc<Function>>;
/// What names mean outside the loop.
#[derive(Clone, Copy)]
struct Lookup<'a> {
    types: &'a Types<'a>,
    functions: Option<&'a Functions>,
}
impl Lookup<'_> {
    fn get(&self, n: &str) -> Option<(&'static str, bool)> {
        (self.types)(n)
    }
}
impl Plan {
    fn slot(&mut self, kind: Kind, init: Init, mutable: bool) -> Reg {
        let id = self.slots.len();
        self.slots.push(Slot {
            kind,
            init,
            mutable,
        });
        id
    }
    fn resolve(&mut self, n: &str, lookup: &Lookup) -> Option<Reg> {
        if let Some(&r) = self.names.get(n) {
            return Some(r);
        }
        let (t, m) = lookup.get(n)?;
        let r = self.slot(Kind::of(t)?, Init::Outer, m);
        self.names.insert(n.into(), r);
        self.captures.push((n.into(), r));
        Some(r)
    }
    fn lower(&mut self, e: &Expr, lookup: &Lookup) -> Option<Reg> {
        self.size += 1;
        if self.size > MOST_EXPRESSIONS {
            return None;
        }
        match e {
            Expr::Lit(v) => {
                let x = Number::from(v)?;
                Some(self.slot(x.kind(), Init::Constant(x), false))
            }
            Expr::Name(n) => self.resolve(n, lookup),
            Expr::Binary(op, a, b) => {
                let op = Op::parse(op)?;
                let (a, b) = self.pair(a, b, lookup)?;
                let k = self.slots[a].kind;
                if let (Init::Constant(x), Init::Constant(y)) =
                    (self.slots[a].init, self.slots[b].init)
                    && let Some(value) = op.eval(x, y)
                {
                    return Some(self.slot(k, Init::Constant(value), false));
                }
                let r = self.slot(k, Init::Temp, false);
                self.ops.push(Inst::Calc(r, op, a, b));
                Some(r)
            }
            Expr::Index(a, i) if self.full => {
                let (array, kind) = self.array(a, lookup)?;
                let i = self.lower(i, lookup)?;
                if self.slots[i].kind != Kind::Int {
                    return None;
                }
                let r = self.slot(kind, Init::Temp, false);
                self.ops.push(Inst::Load(r, array, i));
                Some(r)
            }
            Expr::Call(f, args) if self.full && f == "len" => {
                let [a] = args.as_slice() else { return None };
                let (array, _) = self.array(a, lookup)?;
                let r = self.slot(Kind::Int, Init::Temp, false);
                self.ops.push(Inst::Length(r, array));
                Some(r)
            }
            Expr::Call(f, args) if self.full => {
                if lookup.functions?.contains_key(f) {
                    let answer = self.inline(f, args, Answer::Number(None), lookup)?;
                    let Answer::Number(r) = answer else {
                        return None;
                    };
                    return r;
                }
                let ([x], Some(f)) = (args.as_slice(), Math::parse(f)) else {
                    return None;
                };
                let x = self.lower(x, lookup)?;
                Some(self.math(f, x))
            }
            _ => None,
        }
    }
    fn math(&mut self, f: Math, x: Reg) -> Reg {
        let r = self.slot(Kind::Float, Init::Temp, false);
        self.ops.push(Inst::Math(r, f, x));
        r
    }
    /// Writes out the body of a function in place of a call. Its names are its own: it
    /// sees its parameters and nothing around the call.
    fn inline(
        &mut self,
        name: &str,
        args: &[Expr],
        answer: Answer,
        lookup: &Lookup,
    ) -> Option<Answer> {
        // `attempt` is looked for before the user's functions.
        if self.calls.len() == MOST_NESTED
            || name == "attempt"
            || self.calls.iter().any(|c| c.function == name)
        {
            return None;
        }
        let f = lookup.functions?.get(name)?.clone();
        if f.0.len() != args.len() || !returns(&f.2) {
            return None;
        }
        let (mut names, mut arrays) = (HashMap::new(), HashMap::new());
        for ((n, ty), e) in f.0.iter().zip(args) {
            let known = if let Some((a, kind)) = self.array(e, lookup) {
                arrays.insert(n.to_string(), a);
                kind.list()
            } else {
                let mut r = self.lower(e, lookup)?;
                if self.slots[r].mutable {
                    // Parameters cannot be changed, whatever they come from.
                    let own = self.slot(self.slots[r].kind, Init::Temp, false);
                    self.ops.push(Inst::Copy(own, r));
                    r = own
                }
                names.insert(n.to_string(), r);
                self.slots[r].kind.ty()
            };
            if !ty.is_empty() && ty != known {
                return None;
            }
        }
        if names.len() + arrays.len() != f.0.len() {
            return None;
        }
        self.calls.push(Inline {
            function: name.into(),
            arrays,
            answer,
            ends: vec![],
        });
        self.nested = self.nested.max(self.calls.len());
        let outside = std::mem::replace(&mut self.names, names);
        let inside = Lookup {
            types: &|_| None,
            functions: lookup.functions,
        };
        // There is no loop in the function that `continue` could belong to.
        self.block(&f.2, &mut vec![], &inside)?;
        self.names = outside;
        let mut call = self.calls.pop()?;
        if matches!(f.2.last(), Some((_, Stmt::Return(_)))) {
            // The last `return` is where the code goes on anyway.
            self.ops.pop();
            call.ends.pop();
        }
        self.jumps |= !call.ends.is_empty();
        self.fill(call.ends);
        let ty = match call.answer {
            Answer::Number(r) => self.slots[r?].kind.ty(),
            Answer::Test(..) => "Bool",
        };
        (f.1.is_empty() || f.1 == ty).then_some(call.answer)
    }
    fn answer(&mut self, e: &Expr, lookup: &Lookup) -> Option<()> {
        let test = match self.calls.last()?.answer {
            Answer::Test(when, _) => Some(when),
            Answer::Number(_) => None,
        };
        if let Some(when) = test {
            let mut found = self.condition(e, when, lookup)?;
            if let Answer::Test(_, holes) = &mut self.calls.last_mut()?.answer {
                holes.append(&mut found)
            }
        } else {
            let x = self.lower(e, lookup)?;
            let kind = self.slots[x].kind;
            let to = match self.calls.last()?.answer {
                Answer::Number(Some(r)) => r,
                _ => self.slot(kind, Init::Temp, false),
            };
            if self.slots[to].kind != kind {
                return None;
            }
            self.ops.push(Inst::Copy(to, x));
            self.calls.last_mut()?.answer = Answer::Number(Some(to))
        }
        let end = self.ops.len();
        self.ops.push(Inst::Jump(0));
        self.calls.last_mut()?.ends.push(end);
        Some(())
    }
    fn array(&mut self, e: &Expr, lookup: &Lookup) -> Option<(usize, Kind)> {
        let Expr::Name(n) = e else { return None };
        // Everything bound in the loop is a number.
        if self.names.contains_key(n) {
            return None;
        }
        if let Some(call) = self.calls.last() {
            let i = *call.arrays.get(n)?;
            return Some((i, self.arrays[i].kind));
        }
        if let Some(i) = self.arrays.iter().position(|a| a.name.as_ref() == Some(n)) {
            return Some((i, self.arrays[i].kind));
        }
        let ty = lookup.get(n)?.0;
        let kind = [Kind::Int, Kind::Float]
            .into_iter()
            .find(|k| k.list() == ty)?;
        self.arrays.push(List {
            name: Some(n.clone()),
            kind,
            written: false,
        });
        Some((self.arrays.len() - 1, kind))
    }
    /// Both sides of an operator, as registers of one kind.
    fn pair(&mut self, a: &Expr, b: &Expr, lookup: &Lookup) -> Option<(Reg, Reg)> {
        let (mut a, mut b) = (self.lower(a, lookup)?, self.lower(b, lookup)?);
        if self.slots[a].kind != self.slots[b].kind {
            if !self.full {
                return None;
            }
            let int = if self.slots[a].kind == Kind::Int {
                &mut a
            } else {
                &mut b
            };
            // The interpreter converts the same way.
            *int = match self.slots[*int].init {
                Init::Constant(Number::I(x)) => {
                    self.slot(Kind::Float, Init::Constant(Number::F(x as f64)), false)
                }
                _ => self.math(Math::Real, *int),
            }
        }
        Some((a, b))
    }
    fn hole(&mut self, op: Inst, holes: &mut Holes) {
        self.jumps = true;
        holes.push(self.ops.len());
        self.ops.push(op)
    }
    fn fill(&mut self, holes: Holes) {
        let here = self.ops.len();
        for h in holes {
            match &mut self.ops[h] {
                Inst::Jump(to) | Inst::Branch { to, .. } => *to = here,
                _ => unreachable!("only jumps are holes"),
            }
        }
    }
    /// Jumps when the condition gives `when`, else falls through.
    fn condition(&mut self, e: &Expr, when: bool, lookup: &Lookup) -> Option<Holes> {
        self.size += 1;
        if self.size > MOST_EXPRESSIONS {
            return None;
        }
        match e {
            Expr::Call(f, args) if self.full => {
                match self.inline(f, args, Answer::Test(when, vec![]), lookup)? {
                    Answer::Test(_, holes) => Some(holes),
                    Answer::Number(_) => None,
                }
            }
            Expr::Not(e) => self.condition(e, !when, lookup),
            Expr::Lit(Value::Bool(x)) => {
                let mut holes = vec![];
                if *x == when {
                    self.hole(Inst::Jump(0), &mut holes)
                }
                Some(holes)
            }
            Expr::Binary(op, a, b) if matches!(op.as_str(), "&&" | "||") => {
                // The value of the left side that decides without the right side.
                let decides = op == "||";
                let mut holes = self.condition(a, decides, lookup)?;
                let mut right = self.condition(b, when, lookup)?;
                if decides == when {
                    holes.append(&mut right);
                    return Some(holes);
                }
                self.fill(holes);
                Some(right)
            }
            Expr::Binary(op, a, b) => {
                let test = Test::parse(op)?;
                let (a, b) = self.pair(a, b, lookup)?;
                let mut holes = vec![];
                let to = 0;
                self.hole(
                    Inst::Branch {
                        test,
                        a,
                        b,
                        when,
                        to,
                    },
                    &mut holes,
                );
                Some(holes)
            }
            _ => None,
        }
    }
    pub fn build(input: &str, body: &Block, full: bool, types: &Types) -> Option<Self> {
        let functions = None;
        Self::over(input, Over::Range, body, full, &Lookup { types, functions })
    }
    fn over(input: &str, over: Over, body: &Block, full: bool, lookup: &Lookup) -> Option<Self> {
        let mut p = Self {
            full,
            ..Self::default()
        };
        let mut id = p.slot(Kind::Int, Init::Counter, false);
        if let Over::Array(b) = over {
            let kind = Kind::stored(b)?;
            p.arrays.push(List {
                name: None,
                kind,
                written: false,
            });
            let x = p.slot(kind, Init::Temp, false);
            p.ops.push(Inst::Load(x, 0, id));
            id = x
        }
        if let Over::While(c) = over {
            let go = p.condition(c, true, lookup)?;
            p.jumps = true;
            p.ops.push(Inst::Stop);
            p.fill(go)
        } else {
            p.names.insert(input.into(), id);
        }
        let mut next = vec![];
        p.block(body, &mut next, lookup)?;
        p.fill(next);
        if p.writes.is_empty() && !p.stores() {
            return None;
        }
        p.prune();
        Some(p)
    }
    /// Whether arrays change, so that a failed run cannot simply start again.
    pub fn stores(&self) -> bool {
        self.arrays.iter().any(|a| a.written)
    }
    // `next` collects the jumps made by `continue`.
    fn block(&mut self, body: &Block, next: &mut Holes, lookup: &Lookup) -> Option<()> {
        let mut bound = vec![];
        for (_, stmt) in body {
            let (n, m, t, e, set) = match stmt {
                Stmt::Bind(n, m, t, e) => (n.as_ref(), *m, t.as_str(), e, false),
                Stmt::Set(n, e) => (n.as_ref(), false, "", e, true),
                Stmt::If(c, yes, no) if self.full => {
                    let otherwise = self.condition(c, false, lookup)?;
                    self.block(yes, next, lookup)?;
                    if no.is_empty() {
                        self.fill(otherwise);
                        continue;
                    }
                    let mut end = vec![];
                    self.hole(Inst::Jump(0), &mut end);
                    self.fill(otherwise);
                    self.block(no, next, lookup)?;
                    self.fill(end);
                    continue;
                }
                // Whatever follows in this block never runs, but it still has to be plain
                // arithmetic. That only costs speed.
                Stmt::Return(e) if !self.calls.is_empty() => {
                    self.answer(e, lookup)?;
                    continue;
                }
                Stmt::Continue if self.full && self.calls.is_empty() => {
                    self.hole(Inst::Jump(0), next);
                    continue;
                }
                Stmt::Break if self.full && self.calls.is_empty() => {
                    self.jumps = true;
                    self.ops.push(Inst::Stop);
                    continue;
                }
                _ => return None,
            };
            if self.full
                && (set || !m && t.is_empty())
                && let Some((i, x)) = e.set_at(n)
            {
                let (array, kind) = self.array(&Expr::Name(n.into()), lookup)?;
                // Parameters are arrays too, but cannot be written.
                if !self.calls.is_empty() || !lookup.get(n)?.1 {
                    return None;
                }
                let (i, x) = (self.lower(i, lookup)?, self.lower(x, lookup)?);
                if self.slots[i].kind != Kind::Int || self.slots[x].kind != kind {
                    return None;
                }
                self.arrays[array].written = true;
                self.ops.push(Inst::Store(array, i, x));
                continue;
            }
            let rhs = self.lower(e, lookup)?;
            let k = self.slots[rhs].kind;
            if !t.is_empty() && t != k.ty() {
                return None;
            }
            let array = self.calls.last().is_some_and(|c| c.arrays.contains_key(n));
            let existing = array || self.names.contains_key(n) || lookup.get(n).is_some();
            let dst = if set || (!m && t.is_empty() && existing) {
                let r = self.resolve(n, lookup)?;
                let slot = &self.slots[r];
                if !slot.mutable || slot.kind != k {
                    return None;
                }
                if matches!(slot.init, Init::Outer) && !self.writes.contains(&r) {
                    self.writes.push(r)
                }
                r
            } else {
                // Leave shadowing to normal lexical resolution.
                if existing {
                    return None;
                }
                let r = self.slot(k, Init::Temp, m);
                self.names.insert(n.into(), r);
                bound.push(n);
                r
            };
            self.ops.push(Inst::Copy(dst, rhs));
        }
        for n in bound {
            self.names.remove(n);
            // Inside a function the names around the call do not matter.
            if self.calls.is_empty() {
                self.locals.push(n.into())
            }
        }
        Some(())
    }
    fn prune(&mut self) {
        // All loop-carried stores are roots. Keep trapping instructions even
        // when their result is unused, preserving checked arithmetic semantics.
        let mut live = vec![false; self.slots.len()];
        for &r in &self.writes {
            live[r] = true
        }
        // A write kills the older value only when every path passes it.
        let straight = !self.jumps;
        let mut keep = vec![true; self.ops.len()];
        for (keep, &op) in keep.iter_mut().zip(&self.ops).rev() {
            match op {
                Inst::Copy(dst, src) => {
                    if !live[dst] && !matches!(self.slots[dst].init, Init::Outer) {
                        *keep = false;
                        continue;
                    }
                    live[dst] &= !straight;
                    live[src] = true
                }
                Inst::Calc(dst, op, a, b) => {
                    if !live[dst]
                        && self.slots[dst].kind == Kind::Float
                        && !matches!(op, Op::Div | Op::Rem)
                    {
                        *keep = false;
                        continue;
                    }
                    live[dst] &= !straight;
                    live[a] = true;
                    live[b] = true
                }
                Inst::Branch { a, b, .. } => {
                    live[a] = true;
                    live[b] = true
                }
                // Kept even when unused, because it can fail.
                Inst::Load(dst, _, i) => {
                    live[dst] &= !straight;
                    live[i] = true
                }
                Inst::Length(dst, _) => {
                    if !live[dst] {
                        *keep = false;
                        continue;
                    }
                    live[dst] &= !straight
                }
                Inst::Math(dst, _, x) => {
                    if !live[dst] {
                        *keep = false;
                        continue;
                    }
                    live[dst] &= !straight;
                    live[x] = true
                }
                Inst::Store(_, i, x) => {
                    live[i] = true;
                    live[x] = true
                }
                Inst::Jump(_) | Inst::Stop => {}
            }
        }
        // Where each instruction, and the end, moves to.
        let mut moved = Vec::with_capacity(keep.len() + 1);
        let mut count = 0;
        for &k in &keep {
            moved.push(count);
            count += usize::from(k)
        }
        moved.push(count);
        let mut keep = keep.into_iter();
        self.ops.retain(|_| keep.next().unwrap_or(true));
        for op in &mut self.ops {
            if let Inst::Jump(to) | Inst::Branch { to, .. } = op {
                *to = moved[*to]
            }
        }
    }
    /// Everything that decides the machine code, and nothing else: names do not matter.
    pub fn key(&self) -> Vec<u64> {
        let mut key = Vec::with_capacity(2 * self.slots.len() + 4 * self.ops.len() + 8);
        key.push(self.slots.len() as u64);
        for s in &self.slots {
            let kind = u64::from(s.kind == Kind::Float);
            match s.init {
                Init::Constant(Number::I(x)) => key.extend([2 + kind, x as u64]),
                Init::Constant(Number::F(x)) => key.extend([2 + kind, x.to_bits()]),
                _ => key.push(kind),
            }
        }
        for op in &self.ops {
            match *op {
                Inst::Copy(d, x) => key.extend([9, d as u64, x as u64]),
                Inst::Calc(d, op, x, y) => key.extend([op as u64, d as u64, x as u64, y as u64]),
                Inst::Jump(to) => key.extend([10, to as u64]),
                Inst::Stop => key.push(11),
                Inst::Load(d, a, i) => key.extend([13, d as u64, a as u64, i as u64]),
                Inst::Length(d, a) => key.extend([14, d as u64, a as u64]),
                Inst::Store(a, i, x) => key.extend([16, a as u64, i as u64, x as u64]),
                Inst::Math(d, f, x) => key.extend([15, d as u64, f as u64, x as u64]),
                Inst::Branch {
                    test,
                    a,
                    b,
                    when,
                    to,
                } => key.extend([
                    12,
                    test as u64,
                    a as u64,
                    b as u64,
                    u64::from(when),
                    to as u64,
                ]),
            }
        }
        key.push(u64::MAX);
        key.push(self.arrays.len() as u64);
        key.extend(self.captures.iter().map(|c| c.1 as u64));
        key.push(u64::MAX);
        key.extend(self.writes.iter().map(|&r| r as u64));
        key
    }
    /// Whether building this plan again for the current variables would give the same plan.
    fn fits(&self, vm: &Vm, source: Option<&Buffer>) -> bool {
        self.shallow(vm)
            && self.names.iter().all(|(n, &r)| match self.slots[r].init {
                Init::Outer => vm.read(n).is_some_and(|(v, m, _)| {
                    *m == self.slots[r].mutable && Kind::of(v.ty()) == Some(self.slots[r].kind)
                }),
                _ => true,
            })
            && self.locals.iter().all(|n| vm.read(n).is_none())
            && self.arrays.iter().all(|a| {
                Self::buffer(a, vm, source).and_then(Kind::stored) == Some(a.kind)
                    && (!a.written
                        || a.name
                            .as_ref()
                            .is_some_and(|n| matches!(vm.read(n), Some((_, true, _)))))
            })
    }
    /// Whether the interpreter could make the calls that are written out.
    fn shallow(&self, vm: &Vm) -> bool {
        self.nested + vm.depth <= fast::DEEPEST
    }
    fn buffer<'a>(array: &List, vm: &'a Vm, source: Option<&'a Buffer>) -> Option<&'a Buffer> {
        let Some(n) = &array.name else { return source };
        match &vm.peek(n)?.0 {
            Value::Array(b) => Some(b),
            _ => None,
        }
    }
    /// The array of a name, for writing.
    fn owned<'a>(array: &List, vm: &'a mut Vm) -> Option<&'a mut Rc<Buffer>> {
        match &mut vm.lookup(array.name.as_ref()?).ok()?.0 {
            Value::Array(b) => Some(b),
            _ => None,
        }
    }
    /// Address and length of each array, for machine code. They stay valid until the
    /// interpreter runs again.
    pub fn views(
        &self,
        vm: &mut Vm,
        source: Option<&Buffer>,
        mut put: impl FnMut(i64),
    ) -> Option<()> {
        for a in &self.arrays {
            // Writing makes a copy first when another variable has the same array.
            let (at, len) = if a.written {
                match (Rc::make_mut(Self::owned(a, vm)?), a.kind) {
                    (Buffer::Int(v), Kind::Int) => (v.as_mut_ptr() as usize, v.len()),
                    (Buffer::Real(v), Kind::Float) => (v.as_mut_ptr() as usize, v.len()),
                    _ => return None,
                }
            } else {
                match (Self::buffer(a, vm, source)?, a.kind) {
                    (Buffer::Int(v), Kind::Int) => (v.as_ptr() as usize, v.len()),
                    (Buffer::Real(v), Kind::Float) => (v.as_ptr() as usize, v.len()),
                    _ => return None,
                }
            };
            put(at as i64);
            put(len as i64)
        }
        Some(())
    }
    /// None: nothing has happened.
    pub fn execute(
        &self,
        vm: &mut Vm,
        range: std::ops::Range<i64>,
        source: Option<&Buffer>,
    ) -> Option<Ran> {
        let mut reg: Vec<_> = self
            .slots
            .iter()
            .map(|s| match s.init {
                Init::Constant(v) => v,
                _ => Number::I(0),
            })
            .collect();
        for (n, r) in &self.captures {
            reg[*r] = Number::from(&vm.lookup(n).ok()?.0)?
        }
        if self
            .arrays
            .iter()
            .any(|a| Self::buffer(a, vm, source).and_then(Kind::stored) != Some(a.kind))
        {
            return None;
        }
        // Taken out of their variables, so that they are copied only when shared.
        let mut taken: Vec<_> = self
            .arrays
            .iter()
            .map(|a| {
                let empty = Rc::new(Buffer::Int(vec![]));
                a.written
                    .then(|| Some(std::mem::replace(Self::owned(a, vm)?, empty)))
                    .flatten()
            })
            .collect();
        let mut arrays: Vec<_> = self
            .arrays
            .iter()
            .zip(&mut taken)
            .map(|(a, taken)| match taken.take() {
                Some(b) => Some(Open::Written(b)),
                None => Self::buffer(a, vm, source).map(Open::Read),
            })
            .collect::<Option<_>>()?;
        let ran = self.rounds(&mut reg, &mut arrays, range);
        let written: Vec<_> = arrays
            .into_iter()
            .map(|a| match a {
                Open::Written(b) => Some(b),
                Open::Read(_) => None,
            })
            .collect();
        for (a, b) in self.arrays.iter().zip(written) {
            if let (Some(b), Some(to)) = (b, Self::owned(a, vm).filter(|_| a.written)) {
                *to = b
            }
        }
        // Without stores a failure leaves the variables alone, and the caller starts again.
        let ran = ran?;
        for (n, r) in &self.captures {
            if self.writes.contains(r) {
                vm.lookup(n).ok()?.0 = reg[*r].as_value()
            }
        }
        Some(ran)
    }
    fn rounds(
        &self,
        reg: &mut [Number],
        arrays: &mut [Open],
        range: std::ops::Range<i64>,
    ) -> Option<Ran> {
        let stores = self.stores();
        // What the current round has changed.
        let mut before: Vec<Number> = vec![];
        let mut undo: Vec<(usize, Number, Number)> = vec![];
        for i in range {
            if stores {
                undo.clear();
                before.clear();
                before.extend(self.writes.iter().map(|&r| reg[r]))
            }
            reg[0] = Number::I(i);
            match self.round(reg, arrays, &mut undo) {
                Some(true) => {}
                Some(false) => return Some(Ran::Done(End::Stopped)),
                None if !stores => return None,
                None => {
                    for &(a, i, x) in undo.iter().rev() {
                        arrays[a].set(i, x);
                    }
                    for (&r, &x) in self.writes.iter().zip(&before) {
                        reg[r] = x
                    }
                    return Some(Ran::Until(i));
                }
            }
        }
        Some(Ran::Done(End::Rounds))
    }
    /// Whether to go on with the next round. None: failed.
    #[inline(always)]
    fn round(
        &self,
        reg: &mut [Number],
        arrays: &mut [Open],
        undo: &mut Vec<(usize, Number, Number)>,
    ) -> Option<bool> {
        let mut at = 0;
        while let Some(&op) = self.ops.get(at) {
            at += 1;
            match op {
                Inst::Copy(d, x) => reg[d] = reg[x],
                Inst::Calc(d, f, x, y) => reg[d] = f.eval(reg[x], reg[y])?,
                Inst::Jump(to) => at = to,
                Inst::Branch {
                    test,
                    a,
                    b,
                    when,
                    to,
                } => {
                    if test.holds(reg[a], reg[b]) == when {
                        at = to
                    }
                }
                Inst::Stop => return Some(false),
                Inst::Load(d, a, i) => reg[d] = arrays[a].get(reg[i])?,
                Inst::Length(d, a) => reg[d] = Number::I(arrays[a].buffer().len() as i64),
                Inst::Math(d, f, x) => {
                    reg[d] = Number::F(f.eval(match reg[x] {
                        Number::I(x) => x as f64,
                        Number::F(x) => x,
                    }))
                }
                Inst::Store(a, i, x) => {
                    let old = arrays[a].get(reg[i])?;
                    undo.push((a, reg[i], old));
                    arrays[a].set(reg[i], reg[x])
                }
            }
        }
        Some(true)
    }
    pub fn emit(&self, start: &str, end: &str, slot: impl Fn(&str) -> usize) -> String {
        let mut code = format!("{{let range=({start}).int()?..({end}).int()?;");
        let mut save = String::new();
        for (n, r) in &self.captures {
            let i = slot(n);
            let (get, set) = match self.slots[*r].kind {
                Kind::Int => (format!("v{i}"), format!("r{r}")),
                Kind::Float => (
                    format!(
                        "match &v{i}{{Value::F64(x)=>*x,_=>return Err(\"expected Float64\".into())}}"
                    ),
                    format!("Value::F64(r{r})"),
                ),
            };
            code.push_str(&format!("let mut r{r}={get};"));
            if self.writes.contains(r) {
                save.push_str(&format!("v{i}={set};"))
            }
        }
        for (r, s) in self.slots.iter().enumerate() {
            if let Init::Constant(x) = s.init {
                code.push_str(&format!("let r{r}={};", x.rust()))
            }
        }
        code.push_str("for r0 in range{");
        let mut defined = vec![false; self.slots.len()];
        for &op in &self.ops {
            let (d, x) = match op {
                Inst::Copy(d, x) => (d, format!("r{x}")),
                Inst::Calc(d, f, a, b) => (d, f.rust(self.slots[d].kind, a, b)),
                _ => unreachable!("native plans have no jumps"),
            };
            if !defined[d] && matches!(self.slots[d].init, Init::Temp) {
                code.push_str("let mut ");
                defined[d] = true
            }
            code.push_str(&format!("r{d}={x};"))
        }
        format!("{code}}}{save}}}")
    }
}
impl Open<'_> {
    fn buffer(&self) -> &Buffer {
        match self {
            Self::Read(b) => b,
            Self::Written(b) => b,
        }
    }
    // A negative index becomes a huge one, as in the interpreter.
    fn get(&self, i: Number) -> Option<Number> {
        match (self.buffer(), i) {
            (Buffer::Int(v), Number::I(i)) => v.get(i as usize).map(|&x| Number::I(x)),
            (Buffer::Real(v), Number::I(i)) => v.get(i as usize).map(|&x| Number::F(x)),
            _ => None,
        }
    }
    /// Only for an element that `get` found.
    fn set(&mut self, i: Number, x: Number) {
        if let (Self::Written(b), Number::I(i)) = (self, i) {
            match (Rc::make_mut(b), x) {
                (Buffer::Int(v), Number::I(x)) => v[i as usize] = x,
                (Buffer::Real(v), Number::F(x)) => v[i as usize] = x,
                _ => unreachable!("Plan::block gives both sides one kind"),
            }
        }
    }
}
/// Finds loops that no types of the variables could turn into a plan.
struct Shape<'a> {
    functions: &'a Functions,
    calls: Vec<&'a str>,
    size: usize,
}
impl<'a> Shape<'a> {
    fn plain(&mut self, e: &'a Expr) -> bool {
        self.size += 1;
        self.size <= MOST_EXPRESSIONS
            && match e {
                Expr::Lit(v) => matches!(v, Value::Int(_) | Value::F64(_) | Value::Bool(_)),
                Expr::Name(_) => true,
                Expr::Index(a, i) => matches!(**a, Expr::Name(_)) && self.plain(i),
                Expr::Call(f, args) if f == "len" => matches!(args.as_slice(), [Expr::Name(_)]),
                Expr::Call(f, args) => {
                    args.iter().all(|e| self.plain(e))
                        && match self.functions.get(f) {
                            Some(function) => self.function(f, function),
                            None => Math::parse(f).is_some() && args.len() == 1,
                        }
                }
                Expr::Not(e) => self.plain(e),
                Expr::Binary(_, a, b) => self.plain(a) && self.plain(b),
                _ => false,
            }
    }
    fn function(&mut self, name: &'a str, f: &'a Function) -> bool {
        if self.calls.len() == MOST_NESTED || self.calls.contains(&name) || !returns(&f.2) {
            return false;
        }
        self.calls.push(name);
        let plain = self.block(&f.2);
        self.calls.pop();
        plain
    }
    fn block(&mut self, body: &'a Block) -> bool {
        body.iter().all(|(_, s)| match s {
            Stmt::Bind(n, _, _, e) | Stmt::Set(n, e) => match e.set_at(n) {
                Some((i, x)) => self.calls.is_empty() && self.plain(i) && self.plain(x),
                None => self.plain(e),
            },
            Stmt::If(c, yes, no) => self.plain(c) && self.block(yes) && self.block(no),
            Stmt::Break | Stmt::Continue => self.calls.is_empty(),
            Stmt::Return(e) => !self.calls.is_empty() && self.plain(e),
            _ => false,
        })
    }
}
impl Vm {
    fn plan(
        &self,
        input: &str,
        range: &std::ops::Range<i64>,
        over: Over,
        body: &Block,
    ) -> Option<Plan> {
        if range.end.saturating_sub(range.start) < 32 {
            return None;
        }
        let lookup = Lookup {
            types: &|n| {
                let (v, m, _) = self.read(n)?;
                let ty = match v {
                    Value::Array(b) => Kind::stored(b).map(Kind::list),
                    _ => Kind::of(v.ty()).map(Kind::ty),
                };
                Some((ty.unwrap_or("other"), *m))
            },
            functions: Some(&self.functions),
        };
        Plan::over(input, over, body, true, &lookup).filter(|p| p.shallow(self))
    }
    /// Whether a plan is possible for some types of the variables.
    fn arithmetic(&self, over: Over, body: &Block) -> bool {
        let mut shape = Shape {
            functions: &self.functions,
            calls: vec![],
            size: 0,
        };
        !matches!(over, Over::While(c) if !shape.plain(c)) && shape.block(body)
    }
    pub fn numeric_loop(
        &mut self,
        input: &str,
        range: std::ops::Range<i64>,
        over: Over,
        body: &Block,
    ) -> Option<Ran> {
        self.plan(input, &range, over, body)?
            .execute(self, range, over.array())
    }
    /// What is known about this `for` statement, unless its body is not plain arithmetic.
    pub fn site(
        &mut self,
        input: &Rc<str>,
        range: &std::ops::Range<i64>,
        over: Over,
        body: &Block,
    ) -> Option<Rc<jit::Site>> {
        let known = self.jit.borrow().known(input);
        match known {
            Some(jit::Known::Other(_)) => return None,
            Some(jit::Known::Site(site)) if site.plan.fits(self, over.array()) => {
                return Some(site);
            }
            _ => {}
        }
        let plan = self.plan(input, range, over, body);
        let other = plan.is_none() && !self.arithmetic(over, body);
        let mut jit = self.jit.borrow_mut();
        if other {
            jit.skip(input)
        }
        Some(jit.remember(input, plan?))
    }
}

impl Plan {
    // A mapper can access only its argument and local arithmetic. The synthetic
    // result slot cannot be named by source code. Plan::build rejects other effects.
    pub fn mapper(f: &Function) -> Option<Self> {
        let [(arg, ty)] = f.0.as_slice() else {
            return None;
        };
        if !matches!(ty.as_str(), "" | "Int") || !matches!(f.1.as_str(), "" | "Int") {
            return None;
        }
        let ((line, Stmt::Return(expr)), prefix) = f.2.split_last()? else {
            return None;
        };
        let mut body = prefix.to_vec();
        body.push((*line, Stmt::Set("$result".into(), expr.clone())));
        Self::build(arg, &body, false, &|n| {
            (n == "$result").then_some(("Int", true))
        })
    }
    pub fn map(&self, start: i64, end: i64, workers: usize) -> R<Value> {
        parallel::map(start, end, workers, || {
            let mut regs = self
                .slots
                .iter()
                .map(|s| match s.init {
                    Init::Constant(x) => x,
                    _ => Number::I(0),
                })
                .collect::<Vec<_>>();
            move |i| {
                regs[0] = Number::I(i);
                for &op in &self.ops {
                    match op {
                        Inst::Copy(d, x) => regs[d] = regs[x],
                        Inst::Calc(d, f, x, y) => {
                            if matches!(f, Op::Div | Op::Rem)
                                && matches!(regs[y], Number::I(0) | Number::F(0.0))
                            {
                                return Err("division by zero".into());
                            }
                            regs[d] = f.eval(regs[x], regs[y]).ok_or("integer overflow")?
                        }
                        _ => unreachable!("mappers have no jumps"),
                    }
                }
                match regs[self.writes[0]] {
                    Number::I(v) => Ok(v),
                    _ => Err("expected Int".into()),
                }
            }
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn vm() -> Vm {
        let mut v = Vm::default();
        v.execute("var x = 3\nvar y = 9\nvar loss = 2.0", false)
            .unwrap();
        v
    }
    #[test]
    fn differential() {
        for k in 1..=128 {
            let body=parse(&format!("saved = x\nvar a = y\na += i\nx = (saved * {k} + a) % 1009\ny = (saved + x + i) % 991\nloss = loss * 0.97 + 0.1")).unwrap();
            let mut fast = vm();
            let mut slow = vm();
            assert_eq!(
                fast.numeric_loop("i", -3..70, Over::Range, &body),
                Some(Ran::Done(End::Rounds))
            );
            for i in -3..70 {
                slow.nested(&body, vec![("i".into(), (Value::Int(i), false, None))])
                    .unwrap();
            }
            for n in ["x", "y", "loss"] {
                assert!(
                    fast.read(n).unwrap().0 == slow.read(n).unwrap().0,
                    "{k} {n}"
                )
            }
        }
    }
    #[test]
    fn replay_errors() {
        for (expr, msg) in [
            ("1 / (i - 17)", "division by zero"),
            ("9223372036854775791 + i", "integer overflow"),
            ("1.0 / 0.0", "division by zero"),
        ] {
            let mut v = vm();
            let e = v
                .execute(
                    &format!("for i in 0..100 {{ x += 1; unused = {expr} }}"),
                    false,
                )
                .unwrap_err();
            assert!(e.contains(msg), "{e}");
            assert_eq!(
                v.read("x").unwrap().0.int().unwrap(),
                if expr.starts_with("1.0") { 4 } else { 21 }
            );
        }
    }
    #[test]
    fn folding_and_pruning() {
        let body = parse("unneeded = loss * loss\nx += i % (2 * 3)").unwrap();
        let p = Plan::build("i", &body, true, &|n| match n {
            "x" => Some(("Int", true)),
            "loss" => Some(("Float64", true)),
            _ => None,
        })
        .unwrap();
        assert_eq!(p.ops.len(), 3);
        assert!(
            p.slots
                .iter()
                .any(|s| matches!(s.init, Init::Constant(Number::I(6))))
        );
    }
    #[test]
    fn reject_effects_and_invalid_types() {
        for src in [
            "x = random()",
            "x += true",
            "x += 0.5",
            "if x { x += 1 }",
            "if i > 5 { x += 1; print(x) }",
            "if i > 5 { t = 1 }; x += t",
            "var x = 9; x += 1",
            "x += i; print(x)",
            "x += i; i += 1",
        ] {
            let mut v = vm();
            let body = parse(src).unwrap();
            assert_eq!(v.numeric_loop("i", 0..100, Over::Range, &body), None);
            assert_eq!(v.read("x").unwrap().0.int().unwrap(), 3);
        }
    }
}
