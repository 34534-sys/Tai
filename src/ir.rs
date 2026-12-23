// Typed register IR for straight-line numeric for bodies. Both backends use
// the same plan. No calls or observable effects are admitted into a plan.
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
#[derive(Debug, Clone, Copy)]
pub enum Inst {
    Copy(Reg, Reg),
    Calc(Reg, Op, Reg, Reg),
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
                let a = self.lower(a, lookup)?;
                let b = self.lower(b, lookup)?;
                let k = self.slots[a].kind;
                if k != self.slots[b].kind {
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
            _ => None,
        }
    }
    pub fn build(input: &str, body: &Block, lookup: &Lookup) -> Option<Self> {
        let mut p = Self::default();
        let id = p.slot(Kind::Int, Init::Counter, false);
        p.names.insert(input.into(), id);
        for (_, stmt) in body {
            let (n, m, t, e, set) = match stmt {
                Stmt::Bind(n, m, t, e) => (n, *m, t.as_str(), e, false),
                Stmt::Set(n, e) => (n, false, "", e, true),
                _ => return None,
            };
            let rhs = p.lower(e, lookup)?;
            let k = p.slots[rhs].kind;
            if !t.is_empty() && t != k.ty() {
                return None;
            }
            let existing = p.names.contains_key(n) || lookup(n).is_some();
            let dst = if set || (!m && t.is_empty() && existing) {
                let r = p.resolve(n, lookup)?;
                let slot = &p.slots[r];
                if !slot.mutable || slot.kind != k {
                    return None;
                }
                if matches!(slot.init, Init::Outer) && !p.writes.contains(&r) {
                    p.writes.push(r)
                }
                r
            } else {
                // Leave shadowing to normal lexical resolution.
                if existing {
                    return None;
                }
                let r = p.slot(k, Init::Temp, m);
                p.names.insert(n.clone(), r);
                r
            };
            p.ops.push(Inst::Copy(dst, rhs));
        }
        if p.writes.is_empty() {
            return None;
        }
        p.prune();
        Some(p)
    }
    fn prune(&mut self) {
        // All loop-carried stores are roots. Keep trapping instructions even
        // when their result is unused, preserving checked arithmetic semantics.
        let mut live = vec![false; self.slots.len()];
        for &r in &self.writes {
            live[r] = true
        }
        self.ops.reverse();
        self.ops.retain(|&op| match op {
            Inst::Copy(dst, src) => {
                if !live[dst] && !matches!(self.slots[dst].init, Init::Outer) {
                    return false;
                }
                live[dst] = false;
                live[src] = true;
                true
            }
            Inst::Calc(dst, op, a, b) => {
                if !live[dst]
                    && self.slots[dst].kind == Kind::Float
                    && !matches!(op, Op::Div | Op::Rem)
                {
                    return false;
                }
                live[dst] = false;
                live[a] = true;
                live[b] = true;
                true
            }
        });
        self.ops.reverse()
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
            }
        }
        key.push(u64::MAX);
        key.extend(self.captures.iter().map(|c| c.1 as u64));
        key.push(u64::MAX);
        key.extend(self.writes.iter().map(|&r| r as u64));
        key
    }
    /// Whether building this plan again for the current variables would give the same plan.
    fn fits(&self, vm: &Vm) -> bool {
        self.names.iter().all(|(n, &r)| match self.slots[r].init {
            Init::Outer => vm.read(n).is_some_and(|(v, m, _)| {
                *m == self.slots[r].mutable && Kind::of(v.ty()) == Some(self.slots[r].kind)
            }),
            Init::Temp => vm.read(n).is_none(),
            Init::Counter | Init::Constant(_) => true,
        })
    }
    pub fn execute(&self, vm: &mut Vm, range: std::ops::Range<i64>) -> Option<()> {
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
        for i in range {
            reg[0] = Number::I(i);
            for &op in &self.ops {
                match op {
                    Inst::Copy(d, x) => reg[d] = reg[x],
                    Inst::Calc(d, f, x, y) => reg[d] = f.eval(reg[x], reg[y])?,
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
        Some(())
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
impl Vm {
    fn plan(&self, input: &str, range: &std::ops::Range<i64>, body: &Block) -> Option<Plan> {
        if range.end.saturating_sub(range.start) < 32 {
            return None;
        }
        Plan::build(input, body, &|n| {
            let (v, m, _) = self.read(n)?;
            Some((Kind::of(v.ty()).map_or("other", Kind::ty), *m))
        })
    }
    pub fn numeric_loop(&mut self, input: &str, range: std::ops::Range<i64>, body: &Block) -> bool {
        let Some(plan) = self.plan(input, &range, body) else {
            return false;
        };
        plan.execute(self, range).is_some()
    }
    /// What is known about this `for` statement, unless its body is not plain arithmetic.
    pub fn site(
        &mut self,
        input: &Rc<str>,
        range: &std::ops::Range<i64>,
        body: &Block,
    ) -> Option<Rc<jit::Site>> {
        let known = self.jit.borrow().site(input);
        if let Some(site) = known
            && site.plan.fits(self)
        {
            return Some(site);
        }
        let plan = self.plan(input, range, body)?;
        Some(self.jit.borrow_mut().remember(input, plan))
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
        Self::build(arg, &body, &|n| (n == "$result").then_some(("Int", true)))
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
            assert!(fast.numeric_loop("i", -3..70, &body));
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
        let p = Plan::build("i", &body, &|n| match n {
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
            "var x = 9; x += 1",
            "x += i; print(x)",
            "x += i; i += 1",
        ] {
            let mut v = vm();
            assert!(!v.numeric_loop("i", 0..100, &parse(src).unwrap()));
            assert_eq!(v.read("x").unwrap().0.int().unwrap(), 3);
        }
    }
}
