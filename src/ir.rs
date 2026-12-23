// Typed register IR for numeric for bodies. Both backends use the same plan. No calls
// or observable effects are admitted into a plan. Jumps only go forward, so every
// round ends.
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
#[derive(Default)]
pub struct Plan {
    pub names: HashMap<String, Reg>,
    pub slots: Vec<Slot>,
    pub ops: Vec<Inst>,
    pub captures: Vec<(String, Reg)>,
    pub writes: Vec<Reg>,
    /// Names bound inside the body. They must stay unknown outside it.
    locals: Vec<String>,
    /// Arrays that are read. No name: the one that `for x in xs` goes through. They cannot
    /// change during the loop, because plans have no calls.
    pub arrays: Vec<(Option<String>, Kind)>,
    /// Allows jumps, and an Int constant beside a Float64.
    full: bool,
    pub jumps: bool,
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
type Lookup<'a> = dyn Fn(&str) -> Option<(&'static str, bool)> + 'a;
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
        let (t, m) = lookup(n)?;
        let r = self.slot(Kind::of(t)?, Init::Outer, m);
        self.names.insert(n.into(), r);
        self.captures.push((n.into(), r));
        Some(r)
    }
    fn lower(&mut self, e: &Expr, lookup: &Lookup) -> Option<Reg> {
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
            _ => None,
        }
    }
    fn array(&mut self, e: &Expr, lookup: &Lookup) -> Option<(usize, Kind)> {
        let Expr::Name(n) = e else { return None };
        // Everything bound in the loop is a number.
        if self.names.contains_key(n) {
            return None;
        }
        if let Some(i) = self.arrays.iter().position(|a| a.0.as_ref() == Some(n)) {
            return Some((i, self.arrays[i].1));
        }
        let ty = lookup(n)?.0;
        let kind = [Kind::Int, Kind::Float]
            .into_iter()
            .find(|k| k.list() == ty)?;
        self.arrays.push((Some(n.clone()), kind));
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
            let Init::Constant(Number::I(x)) = self.slots[*int].init else {
                return None;
            };
            *int = self.slot(Kind::Float, Init::Constant(Number::F(x as f64)), false)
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
        match e {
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
    pub fn build(input: &str, body: &Block, full: bool, lookup: &Lookup) -> Option<Self> {
        Self::over(input, Over::Range, body, full, lookup)
    }
    fn over(input: &str, over: Over, body: &Block, full: bool, lookup: &Lookup) -> Option<Self> {
        let mut p = Self {
            full,
            ..Self::default()
        };
        let mut id = p.slot(Kind::Int, Init::Counter, false);
        if let Over::Array(b) = over {
            let kind = Kind::stored(b)?;
            p.arrays.push((None, kind));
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
        if p.writes.is_empty() {
            return None;
        }
        p.prune();
        Some(p)
    }
    // `next` collects the jumps made by `continue`.
    fn block(&mut self, body: &Block, next: &mut Holes, lookup: &Lookup) -> Option<()> {
        let mut bound = vec![];
        for (_, stmt) in body {
            let (n, m, t, e, set) = match stmt {
                Stmt::Bind(n, m, t, e) => (n, *m, t.as_str(), e, false),
                Stmt::Set(n, e) => (n, false, "", e, true),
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
                Stmt::Continue if self.full => {
                    self.hole(Inst::Jump(0), next);
                    continue;
                }
                Stmt::Break if self.full => {
                    self.jumps = true;
                    self.ops.push(Inst::Stop);
                    continue;
                }
                _ => return None,
            };
            let rhs = self.lower(e, lookup)?;
            let k = self.slots[rhs].kind;
            if !t.is_empty() && t != k.ty() {
                return None;
            }
            let existing = self.names.contains_key(n) || lookup(n).is_some();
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
                self.names.insert(n.clone(), r);
                bound.push(n);
                r
            };
            self.ops.push(Inst::Copy(dst, rhs));
        }
        for n in bound {
            self.names.remove(n);
            self.locals.push(n.clone())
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
        self.names.iter().all(|(n, &r)| match self.slots[r].init {
            Init::Outer => vm.read(n).is_some_and(|(v, m, _)| {
                *m == self.slots[r].mutable && Kind::of(v.ty()) == Some(self.slots[r].kind)
            }),
            _ => true,
        }) && self.locals.iter().all(|n| vm.read(n).is_none())
            && self
                .arrays
                .iter()
                .all(|a| Self::buffer(a, vm, source).and_then(Kind::stored) == Some(a.1))
    }
    fn buffer<'a>(
        array: &(Option<String>, Kind),
        vm: &'a Vm,
        source: Option<&'a Buffer>,
    ) -> Option<&'a Buffer> {
        let Some(n) = &array.0 else { return source };
        match &vm.peek(n)?.0 {
            Value::Array(b) => Some(b),
            _ => None,
        }
    }
    /// Address and length of each array, for machine code. They stay valid until the
    /// interpreter runs again.
    pub fn views(&self, vm: &Vm, source: Option<&Buffer>, mut put: impl FnMut(i64)) -> Option<()> {
        for a in &self.arrays {
            let (at, len) = match (Self::buffer(a, vm, source)?, a.1) {
                (Buffer::Int(v), Kind::Int) => (v.as_ptr() as usize, v.len()),
                (Buffer::Real(v), Kind::Float) => (v.as_ptr() as usize, v.len()),
                _ => return None,
            };
            put(at as i64);
            put(len as i64)
        }
        Some(())
    }
    pub fn execute(
        &self,
        vm: &mut Vm,
        range: std::ops::Range<i64>,
        source: Option<&Buffer>,
    ) -> Option<End> {
        let mut end = End::Rounds;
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
        let arrays = self
            .arrays
            .iter()
            .map(|a| Self::buffer(a, vm, source))
            .collect::<Option<Vec<_>>>()?;
        'rounds: for i in range {
            reg[0] = Number::I(i);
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
                    Inst::Stop => {
                        end = End::Stopped;
                        break 'rounds;
                    }
                    // A negative index becomes a huge one, as in the interpreter.
                    Inst::Load(d, a, i) => {
                        reg[d] = match (arrays[a], reg[i]) {
                            (Buffer::Int(v), Number::I(i)) => Number::I(*v.get(i as usize)?),
                            (Buffer::Real(v), Number::I(i)) => Number::F(*v.get(i as usize)?),
                            _ => return None,
                        }
                    }
                    Inst::Length(d, a) => reg[d] = Number::I(arrays[a].len() as i64),
                }
            }
        }
        // Transactional: on any arithmetic failure the caller can replay the
        // original body to preserve line information and partially completed writes.
        for (n, r) in &self.captures {
            if self.writes.contains(r) {
                vm.lookup(n).ok()?.0 = reg[*r].as_value()
            }
        }
        Some(end)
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
/// Whether a plan is possible for some types of the variables.
fn arithmetic(over: Over, body: &Block) -> bool {
    fn plain(e: &Expr) -> bool {
        match e {
            Expr::Lit(v) => matches!(v, Value::Int(_) | Value::F64(_) | Value::Bool(_)),
            Expr::Name(_) => true,
            Expr::Index(a, i) => matches!(**a, Expr::Name(_)) && plain(i),
            Expr::Call(f, args) => f == "len" && matches!(args.as_slice(), [Expr::Name(_)]),
            Expr::Not(e) => plain(e),
            Expr::Binary(_, a, b) => plain(a) && plain(b),
            _ => false,
        }
    }
    fn block(body: &Block) -> bool {
        body.iter().all(|(_, s)| match s {
            Stmt::Bind(_, _, _, e) | Stmt::Set(_, e) => plain(e),
            Stmt::If(c, yes, no) => plain(c) && block(yes) && block(no),
            Stmt::Break | Stmt::Continue => true,
            _ => false,
        })
    }
    !matches!(over, Over::While(c) if !plain(c)) && block(body)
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
        Plan::over(input, over, body, true, &|n| {
            let (v, m, _) = self.read(n)?;
            let ty = match v {
                Value::Array(b) => Kind::stored(b).map(Kind::list),
                _ => Kind::of(v.ty()).map(Kind::ty),
            };
            Some((ty.unwrap_or("other"), *m))
        })
    }
    pub fn numeric_loop(
        &mut self,
        input: &str,
        range: std::ops::Range<i64>,
        over: Over,
        body: &Block,
    ) -> bool {
        self.plan(input, &range, over, body)
            .is_some_and(|plan| plan.execute(self, range, over.array()).is_some())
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
        let mut jit = self.jit.borrow_mut();
        if plan.is_none() && !arithmetic(over, body) {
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
            assert!(fast.numeric_loop("i", -3..70, Over::Range, &body));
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
            "if x < loss { x += 1 }",
            "if i > 5 { x += 1; print(x) }",
            "if i > 5 { t = 1 }; x += t",
            "var x = 9; x += 1",
            "x += i; print(x)",
            "x += i; i += 1",
        ] {
            let mut v = vm();
            assert!(!v.numeric_loop("i", 0..100, Over::Range, &parse(src).unwrap()));
            assert_eq!(v.read("x").unwrap().0.int().unwrap(), 3);
        }
    }
}
