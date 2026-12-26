// Typed register IR for loops and functions of numbers. The interpreter below, the machine
// code and the native compiler use the same plan. No observable effects are admitted: a
// call is allowed only when the body of the function can be written out in its place, or
// when a function calls itself.
use super::*;
pub type Reg = usize;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Int,
    Float,
    /// 0 or 1. No array stores these as plain numbers.
    Bool,
}
impl Kind {
    pub fn of(ty: &str) -> Option<Self> {
        match ty {
            "Int" => Some(Self::Int),
            "Float64" => Some(Self::Float),
            "Bool" => Some(Self::Bool),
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
    pub fn list(self) -> &'static str {
        match self {
            Self::Int => "Array<Int>",
            Self::Float => "Array<Float64>",
            Self::Bool => "Array<Bool>",
        }
    }
    pub fn ty(self) -> &'static str {
        match self {
            Self::Int => "Int",
            Self::Float => "Float64",
            Self::Bool => "Bool",
        }
    }
    /// What kind of number a value is.
    pub fn number(v: &Value) -> Option<Self> {
        match v {
            Value::Int(_) => Some(Self::Int),
            Value::F64(_) => Some(Self::Float),
            Value::Bool(_) => Some(Self::Bool),
            _ => None,
        }
    }
    /// A value of this kind as a register of machine code.
    pub fn word(self, v: &Value) -> Option<i64> {
        match (self, v) {
            (Self::Int, Value::Int(x)) => Some(*x),
            (Self::Float, Value::F64(x)) => Some(x.to_bits() as i64),
            (Self::Bool, Value::Bool(x)) => Some(i64::from(*x)),
            _ => None,
        }
    }
    pub fn value(self, word: i64) -> Value {
        match self {
            Self::Int => Value::Int(word),
            Self::Float => Value::F64(f64::from_bits(word as u64)),
            Self::Bool => Value::Bool(word != 0),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Number {
    I(i64),
    F(f64),
}
impl Number {
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Int(x) => Some(Self::I(*x)),
            Value::Bool(x) => Some(Self::I(i64::from(*x))),
            Value::F64(x) => Some(Self::F(*x)),
            _ => None,
        }
    }
    fn as_value(self, kind: Kind) -> Value {
        match self {
            Self::I(x) => kind.value(x),
            Self::F(x) => Value::F64(x),
        }
    }
    fn real(self) -> f64 {
        match self {
            Self::I(x) => x as f64,
            Self::F(x) => x,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}
impl Op {
    pub fn integers(self, a: i64, b: i64) -> R<i64> {
        match self {
            Self::Add => a.checked_add(b),
            Self::Sub => a.checked_sub(b),
            Self::Mul => a.checked_mul(b),
            Self::Div | Self::Rem if b == 0 => return Err("division by zero".into()),
            Self::Div => a.checked_div(b),
            Self::Rem => a.checked_rem(b),
        }
        .ok_or_else(|| "integer overflow".into())
    }
    /// The operator for any two values.
    #[inline(always)]
    pub fn on(self, a: Value, b: Value) -> R<Value> {
        match (&a, &b) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(self.integers(*a, *b)?)),
            (Value::F64(a), Value::F64(b)) => Ok(Value::F64(match self {
                Self::Add => a + b,
                Self::Sub => a - b,
                Self::Mul => a * b,
                Self::Div | Self::Rem if *b == 0. => return Err("division by zero".into()),
                Self::Div => a / b,
                Self::Rem => a % b,
            })),
            _ => a.binary(Operator::Calc(self).text(), b),
        }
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
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Test {
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
}
impl Test {
    /// The comparison of any two values.
    #[inline(always)]
    pub fn on(self, a: Value, b: Value) -> R<Value> {
        match (&a, &b) {
            (Value::Int(a), Value::Int(b)) => {
                Ok(Value::Bool(self.holds(Number::I(*a), Number::I(*b))))
            }
            (Value::F64(a), Value::F64(b)) => {
                Ok(Value::Bool(self.holds(Number::F(*a), Number::F(*b))))
            }
            _ => a.binary(Operator::Test(self).text(), b),
        }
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
#[derive(Clone, Copy, Debug, PartialEq)]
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
    pub fn parse(name: &str) -> Option<Self> {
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
/// An Int from a Float64, as `int` and `round` do it.
pub fn whole(x: f64, nearest: bool) -> Option<i64> {
    let x = if nearest { x.round() } else { x.trunc() };
    // 2^63 is exact in f64, i64::MAX is not. NaN is not in the range either.
    (-9223372036854775808.0..9223372036854775808.0)
        .contains(&x)
        .then_some(x as i64)
}
#[derive(Debug, Clone, Copy)]
pub enum Inst {
    Copy(Reg, Reg),
    Calc(Reg, Op, Reg, Reg),
    /// Go to an instruction. The number of instructions means the next round. Only the
    /// end of a loop inside goes back.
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
    /// One more, for a counter that is below its end.
    Next(Reg),
    Power(Reg, Reg, Reg),
    /// An Int from a Float64: whether to the nearest one, or without the fraction.
    Whole(Reg, Reg, bool),
    /// A new random number, and the state they come from.
    Random(Reg, Reg),
    /// The answer of the function itself, where the arguments start in `passed`, and how
    /// many calls that are written out are around this one.
    Call(Reg, usize, usize),
    /// Fails if so many more calls inside each other are too many.
    Deep(usize),
    /// Leaves the function with this answer.
    Return(Reg),
}
impl Inst {
    /// The register it gives a value.
    pub fn target(self) -> Option<Reg> {
        match self {
            Self::Copy(d, _)
            | Self::Calc(d, ..)
            | Self::Load(d, ..)
            | Self::Length(d, _)
            | Self::Math(d, ..)
            | Self::Next(d)
            | Self::Power(d, ..)
            | Self::Whole(d, ..)
            | Self::Random(d, _)
            | Self::Call(d, ..) => Some(d),
            Self::Jump(_)
            | Self::Branch { .. }
            | Self::Stop
            | Self::Deep(_)
            | Self::Store(..)
            | Self::Return(_) => None,
        }
    }
    /// The registers it reads. The arguments of a call are not among them.
    fn sources(self) -> [Option<Reg>; 2] {
        match self {
            Self::Calc(_, _, a, b)
            | Self::Power(_, a, b)
            | Self::Store(_, a, b)
            | Self::Branch { a, b, .. } => [Some(a), Some(b)],
            Self::Copy(_, a)
            | Self::Load(_, _, a)
            | Self::Math(_, _, a)
            | Self::Whole(_, a, _)
            | Self::Random(_, a)
            | Self::Next(a)
            | Self::Return(a) => [Some(a), None],
            Self::Jump(_) | Self::Stop | Self::Deep(_) | Self::Length(..) | Self::Call(..) => {
                [None, None]
            }
        }
    }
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
    pub name: Option<Word>,
    pub kind: Kind,
    pub written: bool,
    /// A loop inside goes through it, which must not see it change.
    through: bool,
}
/// An array while the interpreter for plans runs.
enum Open<'a> {
    Read(&'a Buffer),
    Written(Rc<Buffer>),
}
#[derive(Default)]
pub struct Plan {
    names: HashMap<Rc<str>, Reg>,
    pub slots: Vec<Slot>,
    pub ops: Vec<Inst>,
    pub captures: Vec<(Word, Reg)>,
    pub writes: Vec<Reg>,
    pub arrays: Vec<List>,
    /// Allows jumps, and an Int constant beside a Float64.
    full: bool,
    pub jumps: bool,
    /// Functions being written out, innermost last.
    calls: Vec<Inline>,
    /// Loops being written out, innermost last: jumps to their next round and to their end.
    /// The main loop has no jumps to its end.
    loops: Vec<(Holes, Option<Holes>)>,
    /// Whether there are loops inside.
    pub looped: bool,
    /// Most calls inside each other. The interpreter limits them.
    pub nested: usize,
    /// Expressions read so far.
    size: usize,
    /// The function that this is, and how many of the first slots are its parameters.
    own: Option<(String, usize)>,
    /// Arguments of the calls that the function makes to itself.
    pub passed: Vec<Reg>,
    /// Its calls to itself are written out once.
    twice: bool,
    /// How many instructions one call takes, without others that are written out.
    pub steps: usize,
    /// What `return` gives.
    pub answer: Option<Kind>,
    /// Holds the state of `random`.
    pub random: Option<Reg>,
}
// A function that calls another twice, which calls another twice and so on, would grow
// without end.
const MOST_EXPRESSIONS: usize = 4000;
pub const MOST_NESTED: usize = 16;
/// The most instructions of a function whose calls to itself are written out.
const SHORT: usize = 40;
/// A call whose function is written out in place of the call.
struct Inline {
    function: String,
    /// Parameters that are arrays.
    arrays: HashMap<Rc<str>, usize>,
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
#[derive(Clone, PartialEq, Debug)]
pub enum End {
    /// Every round of the range ran.
    Rounds,
    /// `break`, or the condition of `while` became false.
    Stopped,
    /// `return`.
    Answer(Value),
}
/// What happened to a loop.
#[derive(Clone, PartialEq, Debug)]
pub enum Ran {
    Done(End),
    /// Took long enough to be worth machine code. This round comes next, and nothing of it
    /// has happened.
    Paused(i64),
    /// Rounds before this one are complete, and nothing of this one or later ones has
    /// happened. It must run one statement at a time, to report what is wrong.
    Until(i64),
}
pub type Types<'a> = dyn Fn(&str) -> Option<(&'static str, bool)> + 'a;
pub type Functions = HashMap<String, Rc<Function>>;
/// What names mean outside the loop.
#[derive(Clone, Copy)]
pub struct Lookup<'a> {
    pub types: &'a Types<'a>,
    pub functions: Option<&'a Functions>,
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
        self.names.insert(shared(n), r);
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
                let (x, kind) = (Number::from(v)?, Kind::of(v.ty())?);
                Some(self.slot(kind, Init::Constant(x), false))
            }
            Expr::Name(n) => self.resolve(n, lookup),
            Expr::Binary(Operator::Calc(op), a, b) => {
                let op = *op;
                let (a, b) = self.pair(a, b, lookup)?;
                let k = self.slots[a].kind;
                if k == Kind::Bool {
                    return None;
                }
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
                if self.own.as_ref().is_some_and(|own| own.0 == **f) {
                    return if self.twice && self.calls.is_empty() {
                        self.written_out(f, args, lookup)
                    } else {
                        self.again(args, lookup)
                    };
                }
                if lookup.functions?.contains_key(&**f) {
                    let answer = self.inline(f, args, Answer::Number(None), lookup)?;
                    let Answer::Number(r) = answer else {
                        return None;
                    };
                    return r;
                }
                match (&**f, args.as_slice()) {
                    ("random", []) => {
                        let state = *self.random.get_or_insert(self.slots.len());
                        if state == self.slots.len() {
                            self.slot(Kind::Int, Init::Outer, true);
                            self.writes.push(state)
                        }
                        let r = self.slot(Kind::Float, Init::Temp, false);
                        self.ops.push(Inst::Random(r, state));
                        Some(r)
                    }
                    ("pow", [a, b]) => {
                        let (a, b) = (self.number(a, lookup)?, self.number(b, lookup)?);
                        let r = self.slot(Kind::Float, Init::Temp, false);
                        self.ops.push(Inst::Power(r, a, b));
                        Some(r)
                    }
                    ("int" | "round", [x]) => {
                        let x = self.number(x, lookup)?;
                        if self.slots[x].kind == Kind::Int {
                            return Some(x);
                        }
                        let r = self.slot(Kind::Int, Init::Temp, false);
                        self.ops.push(Inst::Whole(r, x, f == "round"));
                        Some(r)
                    }
                    (_, [x]) => {
                        let (f, x) = (Math::parse(f)?, self.number(x, lookup)?);
                        Some(self.math(f, x))
                    }
                    _ => None,
                }
            }
            Expr::Not(_) | Expr::Binary(..) if self.full => {
                let r = self.slot(Kind::Bool, Init::Temp, false);
                let [no, yes] =
                    [0, 1].map(|x| self.slot(Kind::Bool, Init::Constant(Number::I(x)), false));
                self.ops.push(Inst::Copy(r, yes));
                let holes = self.condition(e, true, lookup)?;
                self.ops.push(Inst::Copy(r, no));
                self.fill(holes);
                Some(r)
            }
            _ => None,
        }
    }
    /// An Int or a Float64.
    fn number(&mut self, e: &Expr, lookup: &Lookup) -> Option<Reg> {
        let r = self.lower(e, lookup)?;
        (self.slots[r].kind != Kind::Bool).then_some(r)
    }
    /// A call of the function itself.
    fn again(&mut self, args: &[Expr], lookup: &Lookup) -> Option<Reg> {
        let count = self.own.as_ref()?.1;
        if args.len() != count {
            return None;
        }
        let args = args
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let r = self.lower(e, lookup)?;
                (self.slots[r].kind == self.slots[i].kind).then_some(r)
            })
            .collect::<Option<Vec<_>>>()?;
        let r = self.slot(self.answer?, Init::Temp, false);
        self.ops
            .push(Inst::Call(r, self.passed.len(), self.calls.len()));
        self.passed.extend(args);
        Some(r)
    }
    /// The same, with the function itself in place of the call. How deep it is matters only
    /// when it runs, so it does not count for the check at the start of the function.
    fn written_out(&mut self, f: &str, args: &[Expr], lookup: &Lookup) -> Option<Reg> {
        let nested = std::mem::take(&mut self.nested);
        let answer = self.inline(f, args, Answer::Number(None), lookup)?;
        self.nested = nested;
        match answer {
            Answer::Number(r) => r.filter(|&r| Some(self.slots[r].kind) == self.answer),
            Answer::Test(..) => None,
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
        let own = self.own.as_ref().is_some_and(|own| own.0 == name);
        if self.calls.len() == MOST_NESTED
            || name == "attempt"
            || !own && self.calls.iter().any(|c| c.function == name)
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
                arrays.insert(n.clone(), a);
                kind.list()
            } else {
                let mut r = self.lower(e, lookup)?;
                if self.slots[r].mutable {
                    // Parameters cannot be changed, whatever they come from.
                    let own = self.slot(self.slots[r].kind, Init::Temp, false);
                    self.ops.push(Inst::Copy(own, r));
                    r = own
                }
                names.insert(n.clone(), r);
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
        let check = self.ops.len();
        if own {
            self.ops.push(Inst::Deep(0))
        }
        let outside = std::mem::replace(&mut self.names, names);
        // `break` in the function has nothing to do with a loop around the call.
        let around = std::mem::take(&mut self.loops);
        let inside = Lookup {
            types: &|_| None,
            functions: lookup.functions,
        };
        self.block(&f.2, &inside)?;
        self.names = outside;
        self.loops = around;
        if own {
            self.ops[check] = Inst::Deep(self.nested)
        }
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
        if self.names.contains_key(&**n) {
            return None;
        }
        if let Some(call) = self.calls.last() {
            let i = *call.arrays.get(&**n)?;
            return Some((i, self.arrays[i].kind));
        }
        if let Some(i) = self
            .arrays
            .iter()
            .position(|a| a.name.as_ref().is_some_and(|k| k.name == n.name))
        {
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
            through: false,
        });
        Some((self.arrays.len() - 1, kind))
    }
    /// Both sides of an operator, as registers of one kind.
    fn pair(&mut self, a: &Expr, b: &Expr, lookup: &Lookup) -> Option<(Reg, Reg)> {
        let (mut a, mut b) = (self.lower(a, lookup)?, self.lower(b, lookup)?);
        if self.slots[a].kind != self.slots[b].kind {
            if !self.full || [a, b].iter().any(|&r| self.slots[r].kind == Kind::Bool) {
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
        self.lead(holes, self.ops.len())
    }
    fn lead(&mut self, holes: Holes, place: usize) {
        for h in holes {
            match &mut self.ops[h] {
                Inst::Jump(to) | Inst::Branch { to, .. } => *to = place,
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
            Expr::Call(f, args)
                if self.full && self.own.as_ref().is_none_or(|own| own.0 != **f) =>
            {
                match self.inline(f, args, Answer::Test(when, vec![]), lookup)? {
                    Answer::Test(_, holes) => Some(holes),
                    Answer::Number(_) => None,
                }
            }
            Expr::Name(_) | Expr::Call(..) if self.full => {
                let a = self.lower(e, lookup)?;
                if self.slots[a].kind != Kind::Bool {
                    return None;
                }
                let b = self.slot(Kind::Bool, Init::Constant(Number::I(0)), false);
                Some(self.branch(Test::NotEqual, a, b, when))
            }
            Expr::Not(e) => self.condition(e, !when, lookup),
            Expr::Lit(Value::Bool(x)) => {
                let mut holes = vec![];
                if *x == when {
                    self.hole(Inst::Jump(0), &mut holes)
                }
                Some(holes)
            }
            Expr::Binary(op @ (Operator::And | Operator::Or), a, b) => {
                // The value of the left side that decides without the right side.
                let decides = *op == Operator::Or;
                let mut holes = self.condition(a, decides, lookup)?;
                let mut right = self.condition(b, when, lookup)?;
                if decides == when {
                    holes.append(&mut right);
                    return Some(holes);
                }
                self.fill(holes);
                Some(right)
            }
            Expr::Binary(Operator::Test(test), a, b) => {
                let (a, b) = self.pair(a, b, lookup)?;
                if self.slots[a].kind == Kind::Bool && !matches!(test, Test::Equal | Test::NotEqual)
                {
                    return None;
                }
                Some(self.branch(*test, a, b, when))
            }
            _ => None,
        }
    }
    fn branch(&mut self, test: Test, a: Reg, b: Reg, when: bool) -> Holes {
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
        holes
    }
    pub fn build(input: &str, body: &Block, full: bool, types: &Types) -> Option<Self> {
        let functions = None;
        Self::over(input, Over::Range, body, full, &Lookup { types, functions })
    }
    pub fn over(
        input: &str,
        over: Over,
        body: &Block,
        full: bool,
        lookup: &Lookup,
    ) -> Option<Self> {
        let mut p = Self {
            full,
            ..Self::default()
        };
        let mut id = p.slot(Kind::Int, Init::Counter, false);
        let elements = match over {
            Over::Array(b) => Some(Kind::stored(b)?),
            Over::Range | Over::While(_) => None,
        };
        if let Some(kind) = elements {
            p.arrays.push(List {
                name: None,
                kind,
                written: false,
                through: false,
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
            p.names.insert(shared(input), id);
        }
        p.loops.push((vec![], None));
        p.block(body, lookup)?;
        let (next, _) = p.loops.pop()?;
        p.fill(next);
        if p.writes.is_empty() && !p.stores() && p.answer.is_none()
            || p.arrays.iter().any(|a| a.written && a.through)
        {
            return None;
        }
        p.prune();
        Some(p)
    }
    /// A function of numbers. It can call itself, which needs the kind of its answer. When
    /// the program does not say it, every kind is tried.
    pub fn function(
        name: &str,
        f: &Function,
        kinds: &[Kind],
        functions: &Functions,
    ) -> Option<Self> {
        let all = [Kind::Int, Kind::Float, Kind::Bool];
        let fits = |ty: &str, kind: Kind| ty.is_empty() || ty == kind.ty();
        let known = f.0.iter().zip(kinds).all(|(p, &kind)| fits(&p.1, kind));
        if f.0.len() != kinds.len() || !known || !returns(&f.2) {
            return None;
        }
        let make = |answer: Kind, twice: bool| {
            let mut p = Self {
                full: true,
                own: Some((name.into(), kinds.len())),
                answer: Some(answer),
                twice,
                ..Self::default()
            };
            for ((n, _), &kind) in f.0.iter().zip(kinds) {
                let r = p.slot(kind, Init::Temp, false);
                p.names.insert(n.clone(), r);
            }
            let lookup = Lookup {
                types: &|_| None,
                functions: Some(functions),
            };
            p.block(&f.2, &lookup)?;
            if p.names.len() != kinds.len() || p.random.is_some() {
                return None;
            }
            p.prune();
            p.steps = p.ops.len();
            Some(p)
        };
        let mut answers = all.into_iter().filter(|&k| fits(&f.1, k));
        let (answer, plan) = answers.find_map(|k| Some((k, make(k, false)?)))?;
        // Calling is most of the work of a short function.
        let calls = plan.passed.len() / kinds.len();
        if !(1..=2).contains(&calls) || plan.steps > SHORT {
            return Some(plan);
        }
        let Some(mut twice) = make(answer, true) else {
            return Some(plan);
        };
        twice.steps = plan.steps;
        Some(twice)
    }
    /// How many of the first registers are parameters of the function.
    pub fn parameters(&self) -> usize {
        self.own.as_ref().map_or(0, |own| own.1)
    }
    /// Whether arrays change, so that a failed run cannot simply start again.
    pub fn stores(&self) -> bool {
        self.arrays.iter().any(|a| a.written)
    }
    /// A loop inside the one that this plan is for, or inside a function. `test` jumps when
    /// there is another round.
    fn inside(
        &mut self,
        named: Option<(&Rc<str>, Reg)>,
        start: usize,
        body: &Block,
        lookup: &Lookup,
        test: impl FnOnce(&mut Self) -> Option<Holes>,
    ) -> Option<Holes> {
        self.looped = true;
        self.jumps = true;
        // The variable of a loop may have the name of another one, which comes back later.
        let hidden = named.map(|(n, r)| (n, self.names.insert(n.clone(), r)));
        self.loops.push((vec![], Some(vec![])));
        self.block(body, lookup)?;
        match hidden {
            Some((n, Some(r))) => self.names.insert(n.clone(), r),
            Some((n, None)) => self.names.remove(n),
            None => None,
        };
        let (next, end) = self.loops.pop()?;
        self.fill(next);
        let again = test(self)?;
        self.lead(again, start);
        end
    }
    /// `for` inside: the counter goes from one register to another.
    fn count(
        &mut self,
        n: &Rc<str>,
        [from, to]: [Reg; 2],
        array: Option<usize>,
        body: &Block,
        lookup: &Lookup,
    ) -> Option<()> {
        let at = self.slot(Kind::Int, Init::Temp, false);
        self.ops.push(Inst::Copy(at, from));
        let none = self.branch(Test::Less, at, to, false);
        let start = self.ops.len();
        let mut x = at;
        if let Some(a) = array {
            x = self.slot(self.arrays[a].kind, Init::Temp, false);
            self.ops.push(Inst::Load(x, a, at))
        }
        let end = self.inside(Some((n, x)), start, body, lookup, |p| {
            p.ops.push(Inst::Next(at));
            Some(p.branch(Test::Less, at, to, true))
        })?;
        self.fill(none);
        self.fill(end);
        Some(())
    }
    fn block(&mut self, body: &Block, lookup: &Lookup) -> Option<()> {
        let mut bound = vec![];
        for (_, stmt) in body {
            let (n, m, t, e, set) = match stmt {
                Stmt::Bind(n, m, t, e) => (n, *m, t.as_str(), e, false),
                Stmt::Set(n, e) => (n, false, "", e, true),
                Stmt::If(c, yes, no) if self.full => {
                    let otherwise = self.condition(c, false, lookup)?;
                    self.block(yes, lookup)?;
                    if no.is_empty() {
                        self.fill(otherwise);
                        continue;
                    }
                    let mut end = vec![];
                    self.hole(Inst::Jump(0), &mut end);
                    self.fill(otherwise);
                    self.block(no, lookup)?;
                    self.fill(end);
                    continue;
                }
                Stmt::For(_, n, a, z, body) if self.full => {
                    let [a, z] = [self.lower(a, lookup)?, self.lower(z, lookup)?];
                    if [a, z].iter().any(|&r| self.slots[r].kind != Kind::Int) {
                        return None;
                    }
                    // The end is read once, before the first round.
                    let end = self.slot(Kind::Int, Init::Temp, false);
                    self.ops.push(Inst::Copy(end, z));
                    self.count(n, [a, end], None, body, lookup)?;
                    continue;
                }
                Stmt::Each(_, n, source, body) if self.full => {
                    let (a, _) = self.array(source, lookup)?;
                    self.arrays[a].through = true;
                    let zero = self.slot(Kind::Int, Init::Constant(Number::I(0)), false);
                    let end = self.slot(Kind::Int, Init::Temp, false);
                    self.ops.push(Inst::Length(end, a));
                    self.count(n, [zero, end], Some(a), body, lookup)?;
                    continue;
                }
                Stmt::While(_, c, body) if self.full => {
                    let mut first = vec![];
                    self.hole(Inst::Jump(0), &mut first);
                    let start = self.ops.len();
                    let end = self.inside(None, start, body, lookup, |p| {
                        p.fill(first);
                        p.condition(c, true, lookup)
                    })?;
                    self.fill(end);
                    continue;
                }
                // Whatever follows in this block never runs, but it still has to be plain
                // arithmetic. That only costs speed.
                Stmt::Return(e) if !self.calls.is_empty() => {
                    self.answer(e, lookup)?;
                    continue;
                }
                Stmt::Return(e) if self.full => {
                    let x = self.lower(e, lookup)?;
                    let kind = self.slots[x].kind;
                    if *self.answer.get_or_insert(kind) != kind {
                        return None;
                    }
                    self.jumps = true;
                    self.ops.push(Inst::Return(x));
                    continue;
                }
                Stmt::Continue if self.full => {
                    let mut next = std::mem::take(&mut self.loops.last_mut()?.0);
                    self.hole(Inst::Jump(0), &mut next);
                    self.loops.last_mut()?.0 = next;
                    continue;
                }
                Stmt::Break if self.full => {
                    self.jumps = true;
                    let here = self.ops.len();
                    self.ops.push(match &mut self.loops.last_mut()?.1 {
                        Some(end) => {
                            end.push(here);
                            Inst::Jump(0)
                        }
                        None => Inst::Stop,
                    });
                    continue;
                }
                _ => return None,
            };
            if self.full
                && (set || !m && t.is_empty())
                && let Some((i, x)) = e.set_at(n)
            {
                let (array, kind) = self.array(&Expr::Name(n.clone()), lookup)?;
                // Parameters are arrays too, but cannot be written. A round that fails puts
                // back one old element for each `set_at`, so none may run more than once.
                if !self.calls.is_empty() || self.loops.len() > 1 || !lookup.get(n)?.1 {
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
            let array = self
                .calls
                .last()
                .is_some_and(|c| c.arrays.contains_key(&n.name));
            let existing = array || self.names.contains_key(&n.name) || lookup.get(n).is_some();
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
                self.names.insert(n.name.clone(), r);
                bound.push(&n.name);
                r
            };
            self.ops.push(Inst::Copy(dst, rhs));
        }
        for n in bound {
            self.names.remove(n);
        }
        Some(())
    }
    /// Whether an instruction whose result nobody reads can go. It must have no other
    /// effect, and failing is one: checked arithmetic stays checked.
    fn idle(&self, op: Inst) -> bool {
        match op {
            Inst::Copy(d, _) => !matches!(self.slots[d].init, Init::Outer),
            Inst::Calc(d, op, ..) => {
                self.slots[d].kind == Kind::Float && !matches!(op, Op::Div | Op::Rem)
            }
            Inst::Length(..) | Inst::Math(..) | Inst::Power(..) => true,
            _ => false,
        }
    }
    fn prune(&mut self) {
        // All loop-carried stores are roots.
        let mut live = vec![false; self.slots.len()];
        for &r in self.writes.iter().chain(&self.passed) {
            live[r] = true
        }
        // A write kills the older value only when every path passes it.
        let straight = !self.jumps;
        let mut keep = vec![true; self.ops.len()];
        loop {
            let known = live.iter().filter(|&&x| x).count();
            for (keep, &op) in keep.iter_mut().zip(&self.ops).rev() {
                if let Some(d) = op.target() {
                    *keep = live[d] || !self.idle(op);
                    if !*keep {
                        continue;
                    }
                    live[d] &= !straight
                }
                for r in op.sources().into_iter().flatten() {
                    live[r] = true
                }
            }
            // A loop inside may read further up what it wrote further down.
            if !self.looped || live.iter().filter(|&&x| x).count() == known {
                break;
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
                Inst::Deep(more) => key.extend([23, more as u64]),
                Inst::Load(d, a, i) => key.extend([13, d as u64, a as u64, i as u64]),
                Inst::Length(d, a) => key.extend([14, d as u64, a as u64]),
                Inst::Store(a, i, x) => key.extend([16, a as u64, i as u64, x as u64]),
                Inst::Math(d, f, x) => key.extend([15, d as u64, f as u64, x as u64]),
                Inst::Next(r) => key.extend([17, r as u64]),
                Inst::Power(d, x, y) => key.extend([18, d as u64, x as u64, y as u64]),
                Inst::Whole(d, x, nearest) => {
                    key.extend([19, d as u64, x as u64, u64::from(nearest)])
                }
                Inst::Random(d, r) => key.extend([20, d as u64, r as u64]),
                Inst::Call(d, from, around) => {
                    key.extend([21, d as u64, from as u64, around as u64])
                }
                Inst::Return(x) => key.extend([22, x as u64]),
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
        key.extend(self.random.map(|r| r as u64));
        key
    }
    /// Whether building this plan again for the current variables would give the same plan.
    /// Which variables a loop can see never changes, only what is in them.
    fn fits(&self, vm: &Vm, source: Option<&Buffer>) -> bool {
        self.shallow(vm)
            && self.captures.iter().all(|(n, r)| {
                vm.find(n)
                    .is_some_and(|at| self.slots[*r].kind.word(&vm.stack[at].1.0).is_some())
            })
            && self
                .arrays
                .iter()
                .all(|a| Self::buffer(a, vm, source).and_then(Kind::stored) == Some(a.kind))
    }
    /// Whether the interpreter could make the calls that are written out.
    fn shallow(&self, vm: &Vm) -> bool {
        self.nested + vm.depth <= fast::DEEPEST
    }
    fn buffer<'a>(array: &List, vm: &'a Vm, source: Option<&'a Buffer>) -> Option<&'a Buffer> {
        let Some(n) = &array.name else { return source };
        match &vm.stack[vm.find(n)?].1.0 {
            Value::Array(b) => Some(b),
            _ => None,
        }
    }
    /// The array of a name, for writing.
    fn owned<'a>(array: &List, vm: &'a mut Vm) -> Option<&'a mut Rc<Buffer>> {
        let at = vm.find(array.name.as_ref()?)?;
        match &mut vm.stack[at].1.0 {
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
    /// Runs rounds, and adds the instructions done to `work`, until that is `most`. None: a
    /// round fails, and nothing has happened.
    pub fn execute(
        &self,
        vm: &mut Vm,
        range: std::ops::Range<i64>,
        source: Option<&Buffer>,
        work: &mut u64,
        most: u64,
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
            reg[*r] = Number::from(&vm.stack[vm.find(n)?].1.0)?
        }
        if let Some(r) = self.random {
            reg[r] = Number::I(vm.rng as i64)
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
        let ran = self.rounds(&mut reg, &mut arrays, range, work, most);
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
                let at = vm.find(n)?;
                vm.stack[at].1.0 = reg[*r].as_value(self.slots[*r].kind)
            }
        }
        if let Some(Number::I(x)) = self.random.map(|r| reg[r]) {
            vm.rng = x as u64
        }
        Some(ran)
    }
    fn rounds(
        &self,
        reg: &mut [Number],
        arrays: &mut [Open],
        range: std::ops::Range<i64>,
        work: &mut u64,
        most: u64,
    ) -> Option<Ran> {
        let stores = self.stores();
        // What the current round has changed. A round can also stop in a loop inside.
        let keep = stores || self.looped && most != u64::MAX;
        let mut before: Vec<Number> = vec![];
        let mut undo: Vec<(usize, Number, Number)> = vec![];
        for i in range {
            if *work >= most {
                return Some(Ran::Paused(i));
            }
            if keep {
                undo.clear();
                before.clear();
                before.extend(self.writes.iter().map(|&r| reg[r]))
            }
            reg[0] = Number::I(i);
            match self.round(reg, arrays, &mut undo, work, most) {
                Some(End::Rounds) => {}
                Some(end) => return Some(Ran::Done(end)),
                None => {
                    let paused = keep && *work >= most;
                    if !stores && !paused {
                        return None;
                    }
                    for &(a, i, x) in undo.iter().rev() {
                        arrays[a].set(i, x);
                    }
                    for (&r, &x) in self.writes.iter().zip(&before) {
                        reg[r] = x
                    }
                    return Some(if paused {
                        Ran::Paused(i)
                    } else {
                        Ran::Until(i)
                    });
                }
            }
        }
        Some(Ran::Done(End::Rounds))
    }
    /// `Rounds` when the next round can come. None: failed, or did `most` before its end.
    #[inline(always)]
    fn round(
        &self,
        reg: &mut [Number],
        arrays: &mut [Open],
        undo: &mut Vec<(usize, Number, Number)>,
        work: &mut u64,
        most: u64,
    ) -> Option<End> {
        let mut at = 0;
        while let Some(&op) = self.ops.get(at) {
            at += 1;
            *work += 1;
            // Only a loop inside goes back.
            if let Inst::Jump(to) | Inst::Branch { to, .. } = op
                && to < at
                && *work >= most
            {
                return None;
            }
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
                Inst::Stop => return Some(End::Stopped),
                Inst::Return(x) => return Some(End::Answer(reg[x].as_value(self.slots[x].kind))),
                Inst::Load(d, a, i) => reg[d] = arrays[a].get(reg[i])?,
                Inst::Length(d, a) => reg[d] = Number::I(arrays[a].buffer().len() as i64),
                Inst::Math(d, f, x) => reg[d] = Number::F(f.eval(reg[x].real())),
                Inst::Power(d, x, y) => {
                    reg[d] = Number::F(crate::math::power(reg[x].real(), reg[y].real()))
                }
                Inst::Whole(d, x, nearest) => reg[d] = Number::I(whole(reg[x].real(), nearest)?),
                Inst::Next(r) => reg[r] = Op::Add.eval(reg[r], Number::I(1))?,
                Inst::Random(d, r) => {
                    let Number::I(state) = reg[r] else {
                        return None;
                    };
                    let mut state = state as u64;
                    reg[d] = Number::F(crate::small::random(&mut state));
                    reg[r] = Number::I(state as i64)
                }
                Inst::Store(a, i, x) => {
                    let old = arrays[a].get(reg[i])?;
                    undo.push((a, reg[i], old));
                    arrays[a].set(reg[i], reg[x])
                }
                Inst::Call(..) | Inst::Deep(_) => unreachable!("only functions call themselves"),
            }
        }
        Some(End::Rounds)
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
    /// How many loops are around, without the main one.
    loops: usize,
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
                        && match self.functions.get(&**f) {
                            Some(function) => self.function(f, function),
                            None => match &**f {
                                "random" => args.is_empty(),
                                "pow" => args.len() == 2,
                                "int" | "round" => args.len() == 1,
                                _ => args.len() == 1 && Math::parse(f).is_some(),
                            },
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
    fn inside(&mut self, body: &'a Block) -> bool {
        self.loops += 1;
        let plain = self.block(body);
        self.loops -= 1;
        plain
    }
    fn block(&mut self, body: &'a Block) -> bool {
        body.iter().all(|(_, s)| match s {
            Stmt::Bind(n, _, _, e) | Stmt::Set(n, e) => match e.set_at(n) {
                Some((i, x)) => {
                    self.calls.is_empty() && self.loops == 0 && self.plain(i) && self.plain(x)
                }
                None => self.plain(e),
            },
            Stmt::If(c, yes, no) => self.plain(c) && self.block(yes) && self.block(no),
            Stmt::While(_, c, body) => self.plain(c) && self.inside(body),
            Stmt::For(_, _, a, z, body) => self.plain(a) && self.plain(z) && self.inside(body),
            Stmt::Each(_, _, a, body) => matches!(a, Expr::Name(_)) && self.inside(body),
            Stmt::Break | Stmt::Continue => true,
            Stmt::Return(e) => self.plain(e),
            _ => false,
        })
    }
}
impl Vm {
    fn plan(&self, input: &str, over: Over, body: &Block) -> Option<Plan> {
        let lookup = Lookup {
            types: &|n| {
                let (v, m, _) = self.read(n)?;
                let ty = match v {
                    Value::Array(b) => Kind::stored(b).map(Kind::list),
                    _ => Kind::number(v).map(Kind::ty),
                };
                Some((ty.unwrap_or("other"), *m))
            },
            functions: Some(&self.functions),
        };
        // `return` outside a function is an error.
        Plan::over(input, over, body, true, &lookup)
            .filter(|p| p.shallow(self) && (p.answer.is_none() || self.depth > 0))
    }
    /// Whether a plan is possible for some types of the variables.
    fn arithmetic(&self, over: Over, body: &Block) -> bool {
        let mut shape = Shape {
            functions: &self.functions,
            calls: vec![],
            loops: 0,
            size: 0,
        };
        !matches!(over, Over::While(c) if !shape.plain(c)) && shape.block(body)
    }
    /// What is known about this loop, unless its body is not plain arithmetic.
    pub fn site(
        &mut self,
        id: Loop,
        input: &str,
        over: Over,
        body: &Block,
    ) -> Option<Rc<jit::Site>> {
        if !self.jit.borrow().numbers() {
            return None;
        }
        let known = self.jit.borrow().known(id);
        match known {
            jit::Known::Other => return None,
            jit::Known::Site(site) if site.plan.fits(self, over.array()) => {
                return Some(site);
            }
            _ => {}
        }
        let plan = self.plan(input, over, body);
        let other = plan.is_none() && !self.arithmetic(over, body);
        let mut jit = self.jit.borrow_mut();
        if other {
            jit.set(id, jit::Known::Other)
        }
        Some(jit.remember(id, plan?))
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
        let (slots, ops, result) = (&self.slots, &self.ops, self.writes[0]);
        parallel::map(start, end, workers, || {
            let mut regs = slots
                .iter()
                .map(|s| match s.init {
                    Init::Constant(x) => x,
                    _ => Number::I(0),
                })
                .collect::<Vec<_>>();
            move |i| {
                regs[0] = Number::I(i);
                for &op in ops {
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
                match regs[result] {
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
    /// The body of a loop among the variables of `vm`.
    fn body(src: &str) -> Block {
        let known = ["x", "y", "loss", "i"].map(shared).into_iter().collect();
        parser::parse_after(src, known).unwrap()
    }
    /// Runs a loop by its plan.
    fn planned(v: &mut Vm, range: std::ops::Range<i64>, body: &Block) -> Option<Ran> {
        let plan = v.plan("i", Over::Range, body)?;
        plan.execute(v, range, None, &mut 0, u64::MAX)
    }
    #[test]
    fn differential() {
        for k in 1..=128 {
            let body = body(&format!(
                "saved = x\nvar a = y\na += i\nx = (saved * {k} + a) % 1009\ny = (saved + x + i) % 991\nloss = loss * 0.97 + 0.1"
            ));
            let mut fast = vm();
            let mut slow = vm();
            assert_eq!(
                planned(&mut fast, -3..70, &body),
                Some(Ran::Done(End::Rounds))
            );
            for i in -3..70 {
                let start = slow.stack.len();
                slow.stack.push((shared("i"), (Value::Int(i), false, None)));
                slow.nested(&body, start).unwrap();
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
        let body = body("unneeded = loss * loss\nx += i % (2 * 3)");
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
            let body = body(src);
            assert_eq!(planned(&mut v, 0..100, &body), None);
            assert_eq!(v.read("x").unwrap().0.int().unwrap(), 3);
        }
    }
}
