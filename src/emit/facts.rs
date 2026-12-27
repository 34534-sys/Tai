// What is known at one place of the code.
//
// A number that was found before is still in a register. As long as the variables that it came
// from keep their values nobody has to find it again, nor to make sure again that it is there.
// And an Int may have limits: the number of a round is less than the end of the loop, so one
// more always fits.
//
// This follows the program. A branch begins with what was known before it and with what its
// condition says, and after it only what is true both ways is still known. Nothing is known
// about what a loop changes, because a round may come after another one.
use super::{rows::Row, *};
use crate::{
    moves::{mentions, same},
    uses::is_kept,
};

/// What an Int may be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Limits {
    pub(super) least: i64,
    pub(super) most: i64,
}
impl Limits {
    pub(super) const ALL: Self = Self {
        least: i64::MIN,
        most: i64::MAX,
    };
    /// Of a value that is one of two.
    fn join(self, other: Self) -> Self {
        Self {
            least: self.least.min(other.least),
            most: self.most.max(other.most),
        }
    }
    pub(super) fn has(self, x: i64) -> bool {
        (self.least..=self.most).contains(&x)
    }
    /// 1 when no value is less than zero, and -1 when none is more.
    pub(super) fn sign(self) -> Option<i64> {
        match self {
            Self { least: 0.., .. } => Some(1),
            Self { most: ..=0, .. } => Some(-1),
            _ => None,
        }
    }
    /// Of the answer of an operator, and whether there always is one.
    pub(super) fn of(op: Op, a: Self, b: Self) -> (Self, bool) {
        let size = |x: i64| i128::from(x).abs();
        let ends = |f: fn(i128, i128) -> i128| {
            let all = [a.least, a.most].map(|x| [b.least, b.most].map(|y| f(x.into(), y.into())));
            let all = all.as_flattened();
            let first = (all[0], all[0]);
            all.iter().fold(first, |(l, m), x| (l.min(*x), m.max(*x)))
        };
        let (least, most) = match op {
            Op::Add => ends(|x, y| x + y),
            Op::Sub => ends(|x, y| x - y),
            Op::Mul => ends(|x, y| x * y),
            // A loop that never runs has a counter whose last number is before its first.
            Op::Div if b.least > 0 && b.most >= b.least => ends(|x, y| x / y),
            Op::Div => {
                let most = size(a.least).max(size(a.most));
                (-most, most)
            }
            // It has the sign of the left side, and is not farther from zero.
            Op::Rem => {
                let most = (size(b.least).max(size(b.most)) - 1).max(0);
                let least = i128::from(a.least).clamp(-most, 0);
                (least, i128::from(a.most).clamp(0, most))
            }
        };
        let all = i128::from(i64::MIN)..=i128::from(i64::MAX);
        let fit = |x: i128| x.clamp(*all.start(), *all.end()) as i64;
        let limits = Self {
            least: fit(least),
            most: fit(most),
        };
        (limits, all.contains(&least) && all.contains(&most))
    }
}

/// How a variable gets a value in a loop.
pub(super) enum New<'e> {
    /// The variable begins with it.
    First(&'e Node),
    Later(&'e Node),
    /// All numbers from one to another.
    Count(&'e Node, &'e Node),
    /// Only an element of an array in it changes.
    Inside,
    Any,
}
fn news<'e>(steps: &'e [Step], all: &mut Vec<(usize, New<'e>)>) {
    for (_, act) in steps {
        match act {
            Act::Let(v, x) => all.push((*v, New::First(x))),
            Act::Assign(v, x) => all.push((*v, New::Later(x))),
            Act::For(v, a, z, _) => all.push((*v, New::Count(a, z))),
            Act::SetAt(v, i, x) if Inside::of(*v, i, x).is_some() => all.push((*v, New::Inside)),
            Act::AssignAny(v, _)
            | Act::Push(v, _)
            | Act::SetAt(v, ..)
            | Act::Put(v, ..)
            | Act::Append(v, _)
            | Act::Update(v, ..)
            | Act::Each(v, ..)
            | Act::Rows(v, ..) => all.push((*v, New::Any)),
            Act::If(..)
            | Act::While(..)
            | Act::Return(_)
            | Act::Break
            | Act::Continue
            | Act::Eval(_) => {}
        }
        for b in act.blocks() {
            news(b, all)
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Facts<'e> {
    /// By variable. They mean nothing for values that are no Ints.
    limits: Vec<Limits>,
    /// Expressions whose numbers are in registers, the newest one last.
    there: Vec<(&'e Node, V)>,
    /// Expressions that give an array inside of another value.
    rows: Vec<(&'e Node, Row)>,
    /// So many functions can be written out inside of each other before one of them may be too
    /// deep.
    deep: i64,
}
impl<'e> Facts<'e> {
    /// More numbers would only keep the compiler busy.
    const MOST: usize = 32;
    /// The same for arrays inside of others, which take two or three registers.
    const ROWS: usize = 8;
    /// How deep to look into an expression for its limits.
    const DEEP: usize = 6;
    pub(super) fn new(vars: usize) -> Self {
        Self {
            limits: vec![Limits::ALL; vars],
            there: vec![],
            rows: vec![],
            deep: 0,
        }
    }
    /// What a function knows that is written out here, and has other variables.
    pub(super) fn inside(&self, vars: usize) -> Self {
        Self {
            deep: self.deep,
            ..Self::new(vars)
        }
    }
    /// Whether a function in this many others is known not to be too deep. It is afterwards.
    pub(super) fn goes_deeper(&mut self, level: i64) -> bool {
        let known = level < self.deep;
        self.deep = self.deep.max(level + 1);
        known
    }
    pub(super) fn find(&self, x: &Node) -> Option<V> {
        let mut all = self.there.iter().rev();
        all.find(|(y, _)| same(x, y)).map(|(_, v)| *v)
    }
    /// An array inside of another value, for somebody who changes it or not.
    pub(super) fn row(&self, x: &Node, changes: bool) -> Option<Row> {
        let mut all = self.rows.iter().rev();
        let good = |(y, row): &&(&Node, Row)| (!changes || row.changes()) && same(x, y);
        all.find(good).map(|(_, row)| *row)
    }
    pub(super) fn has_room(&self) -> bool {
        self.rows.len() < Self::ROWS
    }
    /// None of them goes away for a new one, because a loop around may count on it.
    pub(super) fn add_row(&mut self, x: &'e Node, row: Row) {
        if self.has_room() {
            self.rows.push((x, row))
        }
    }
    pub(super) fn rows(&self) -> &[(&'e Node, Row)] {
        &self.rows
    }
    /// Forgets all but the first ones.
    pub(super) fn keep_rows(&mut self, count: usize) {
        self.rows.truncate(count)
    }
    /// The variable gets another value, or its value changes.
    pub(super) fn lose(&mut self, var: usize) {
        self.change_inside(var);
        self.rows.retain(|(x, _)| !mentions(x, var));
        self.limits[var] = Limits::ALL
    }
    /// Its value changes, but all arrays in it stay where they are.
    pub(super) fn change_inside(&mut self, var: usize) {
        self.there.retain(|(x, _)| !mentions(x, var))
    }
    /// The variable has a value with these limits now.
    pub(super) fn set(&mut self, var: usize, limits: Limits) {
        self.lose(var);
        self.limits[var] = limits
    }
    /// What is true here and there.
    pub(super) fn join(mut self, other: &Self) -> Self {
        self.there.retain(|(x, v)| {
            let mut all = other.there.iter();
            all.any(|(y, w)| std::ptr::eq(*x, *y) && v == w)
        });
        self.rows.retain(|(x, row)| {
            let mut all = other.rows.iter();
            all.any(|(y, other)| std::ptr::eq(*x, *y) && row == other)
        });
        for (mine, other) in self.limits.iter_mut().zip(&other.limits) {
            *mine = mine.join(*other)
        }
        self.deep = self.deep.min(other.deep);
        self
    }
    pub(super) fn limits(&self, x: &Node) -> Limits {
        self.limits_in(x, Self::DEEP)
    }
    fn limits_in(&self, x: &Node, deep: usize) -> Limits {
        match &x.kind {
            Kind::Const(Value::Int(x)) => Limits {
                least: *x,
                most: *x,
            },
            Kind::Var(v) if x.ty == Ty::Int => self.limits[*v],
            Kind::Calc(op, p) if x.ty == Ty::Int && deep > 0 => {
                let [a, b] = [&p[0], &p[1]].map(|x| self.limits_in(x, deep - 1));
                Limits::of(*op, a, b).0
            }
            Kind::Bits(Bits::And, p) if deep > 0 => {
                // One that is not below zero has no other bits to give.
                let both = [&p[0], &p[1]].map(|x| self.limits_in(x, deep - 1));
                let most = both.iter().filter(|x| x.least >= 0).map(|x| x.most).min();
                most.map_or(Limits::ALL, |most| Limits { least: 0, most })
            }
            Kind::Bits(Bits::Right, p) if deep > 0 => {
                let x = self.limits_in(&p[0], deep - 1);
                match x.least >= 0 {
                    true => Limits { least: 0, ..x },
                    false => Limits::ALL,
                }
            }
            // No memory has room for more.
            Kind::Length(_) => Limits {
                least: 0,
                most: 1 << 48,
            },
            _ => Limits::ALL,
        }
    }
    /// Goes on where a condition was true, or was not.
    fn learn(&mut self, x: &Node, yes: bool) {
        let Kind::Compare(test, p) = &x.kind else {
            return;
        };
        if p[0].ty != Ty::Int {
            return;
        }
        let test = if yes {
            *test
        } else {
            match test {
                Test::Less => Test::GreaterEqual,
                Test::LessEqual => Test::Greater,
                Test::Greater => Test::LessEqual,
                Test::GreaterEqual => Test::Less,
                Test::Equal => Test::NotEqual,
                Test::NotEqual => Test::Equal,
            }
        };
        let [a, b] = [&p[0], &p[1]].map(|x| self.limits(x));
        self.narrow(&p[0], test, b);
        let turned = match test {
            Test::Less => Test::Greater,
            Test::LessEqual => Test::GreaterEqual,
            Test::Greater => Test::Less,
            Test::GreaterEqual => Test::LessEqual,
            t => t,
        };
        self.narrow(&p[1], turned, a)
    }
    /// A comparison with some number is true.
    fn narrow(&mut self, x: &Node, test: Test, with: Limits) {
        let Kind::Var(v) = x.kind else { return };
        let old = &mut self.limits[v];
        let (least, most) = match test {
            Test::Less => (i64::MIN, with.most.saturating_sub(1)),
            Test::LessEqual => (i64::MIN, with.most),
            Test::Greater => (with.least.saturating_add(1), i64::MAX),
            Test::GreaterEqual => (with.least, i64::MAX),
            Test::Equal => (with.least, with.most),
            Test::NotEqual => return,
        };
        *old = Limits {
            least: old.least.max(least),
            most: old.most.min(most),
        }
    }
    /// Goes on inside of a loop. What is known then is true before each round, and also after
    /// the last one. Gives the variables that change in the loop.
    pub(super) fn repeat(&mut self, b: &'e [Step]) -> Vec<(usize, New<'e>)> {
        let mut all = vec![];
        news(b, &mut all);
        let before = self.limits.clone();
        for (v, new) in &all {
            match new {
                New::Inside => self.change_inside(*v),
                _ => self.lose(*v),
            }
        }
        // The variable has one of these values, whichever round it is. The second time that
        // says more, because the limits of the others are known.
        for _ in 0..2 {
            for (v, _) in &all {
                let news = all.iter().filter(|new| new.0 == *v);
                let mut first = false;
                let limits = news.map(|(v, new)| {
                    first |= matches!(new, New::First(_) | New::Count(..));
                    self.limits_of(*v, new)
                });
                let limits = limits.reduce(Limits::join).unwrap_or(Limits::ALL);
                self.limits[*v] = if first {
                    limits
                } else {
                    limits.join(before[*v])
                }
            }
        }
        all
    }
    fn limits_of(&self, v: usize, new: &New) -> Limits {
        let own = |x: &Node| matches!(x.kind, Kind::Var(w) if w == v);
        match new {
            New::First(x) => self.limits(x),
            New::Later(x) => {
                let all = self.limits(x);
                let Kind::Calc(op, p) = &x.kind else {
                    return all;
                };
                let [a, b] = [&p[0], &p[1]].map(|x| self.limits(x).least >= 0);
                match op {
                    // A value that only grows is never less than the first one.
                    Op::Add if own(&p[0]) && b || own(&p[1]) && a => Limits {
                        least: i64::MAX,
                        ..all
                    },
                    Op::Sub if own(&p[0]) && b => Limits {
                        most: i64::MIN,
                        ..all
                    },
                    _ => all,
                }
            }
            New::Count(a, z) => Limits {
                least: self.limits(a).least,
                most: self.limits(z).most.saturating_sub(1),
            },
            New::Inside | New::Any => Limits::ALL,
        }
    }
}
impl<'e> Emit<'e, '_, '_> {
    /// The number that an expression gives, if a register has it already.
    pub(super) fn known(&mut self, x: &'e Node) -> Option<V> {
        if !is_kept(x) {
            return None;
        }
        let v = self.facts.find(x)?;
        self.still(x, v);
        Some(v)
    }
    /// Remembers the number that an expression gives.
    pub(super) fn note(&mut self, x: &'e Node, v: V) {
        // Only what gives the same each time is the same as itself.
        if is_kept(x) && same(x, x) {
            if self.facts.there.len() == Facts::MOST {
                self.facts.there.remove(0);
            }
            self.facts.there.push((x, v))
        }
    }
    /// Tests find the number once more, and see whether it is the same.
    #[cfg(test)]
    fn still(&mut self, x: &'e Node, v: V) {
        let open = self.open;
        let new = self.aside(|e| {
            e.facts.there.clear();
            e.open_eval(x, None)
        });
        let Got::Number(new) = new else {
            unreachable!("{x:?} gives a number")
        };
        self.open = open;
        let words = [v, new].map(|v| match register(&x.ty) {
            Some(F64) => self.b.ins().bitcast(I64, MemFlagsData::new(), v),
            Some(I8) => self.b.ins().uextend(I64, v),
            _ => v,
        });
        self.outside(support::alike as *const (), &words, None);
    }
    #[cfg(not(test))]
    fn still(&mut self, _: &'e Node, _: V) {}
    /// An error that cannot happen, as far as is known here. Tests make sure of that.
    #[cfg(test)]
    pub(super) fn never(&mut self, bad: V) {
        let words = [self.b.ins().uextend(I64, bad), self.int(0)];
        self.outside(support::alike as *const (), &words, None);
    }
    #[cfg(not(test))]
    pub(super) fn never(&mut self, _: V) {}

    /// Goes to one of two blocks, and gives what is known in each of them.
    pub(super) fn branch(&mut self, x: &'e Node, yes: Block, no: Block) -> [Facts<'e>; 2] {
        match &x.kind {
            Kind::And(p) => {
                let right = self.block();
                let [first, neither] = self.branch(&p[0], right, no);
                self.enter(right);
                self.facts = first;
                let [both, not] = self.branch(&p[1], yes, no);
                [both, neither.join(&not)]
            }
            Kind::Or(p) => {
                let right = self.block();
                let [first, not] = self.branch(&p[0], yes, right);
                self.enter(right);
                self.facts = not;
                let [second, neither] = self.branch(&p[1], yes, no);
                [first.join(&second), neither]
            }
            Kind::Not(x) => {
                let [yes, no] = self.branch(x, no, yes);
                [no, yes]
            }
            Kind::Const(Value::Bool(x)) => {
                self.go(if *x { yes } else { no });
                [self.facts.clone(), self.facts.clone()]
            }
            Kind::Call(u, args, checks) if self.plan.short[*u] && x.ty == Ty::Bool => {
                self.branch_out(*u, args, checks, [yes, no]);
                [self.facts.clone(), self.facts.clone()]
            }
            _ => {
                // The right side of `&&` may not run, so what it makes ends here.
                let (mark, open) = (self.mark(), self.open);
                let v = self.number(x);
                self.clear(mark);
                self.b.ins().brif(v, yes, &[], no, &[]);
                self.open = open;
                [true, false].map(|yes| {
                    let mut facts = self.facts.clone();
                    facts.learn(x, yes);
                    facts
                })
            }
        }
    }
}
