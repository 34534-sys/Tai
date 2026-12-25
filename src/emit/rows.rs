// Arrays inside of other values, in registers.
//
// `g[y][x]` needs the array `g[y]` first, and then all that a view knows about an array. In a
// loop over `x` this is the same in every round. So before a loop starts its code looks at
// the arrays that it needs again and again, if they stay where they are in all rounds.
//
// Nobody may notice that: when something is not as usual, like a `y` without an array, there
// are zeros. As in a view zeros are always right, because the code then goes the long way and
// finds the same error at the same place as before.
//
// `g = set_at(g, y, set_at(g[y], x, v))` changes one element inside of `g`. If nobody else has
// `g` or `g[y]` it changes right there, and all arrays in `g` stay where they are.
use super::{
    facts::{New, stays_known},
    loose::inner,
    *,
};
use crate::moves::{mentions, same};

/// The registers for an array inside of something else.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Row {
    /// The address of the elements.
    data: Variable,
    /// How many elements can be read there.
    seen: Variable,
    /// How many can be changed there. Zero when somebody else may have one of the arrays.
    mine: Option<Variable>,
}
impl Row {
    /// Whether it is good for changes too.
    pub(super) fn changes(&self) -> bool {
        self.mine.is_some()
    }
}
/// A new value for an element inside of an array that is in the array of a variable.
#[derive(Clone, Copy)]
pub(super) struct Inside<'e> {
    /// The inner array.
    pub(super) list: &'e Node,
    pub(super) at: &'e Node,
    pub(super) x: &'e Node,
}
impl<'e> Inside<'e> {
    /// Finds `v = set_at(v, i, set_at(v[i], at, x))`.
    pub(super) fn of(v: usize, i: &Node, new: &'e Node) -> Option<Self> {
        let Kind::Changed(f, old, rest) = &new.kind else {
            return None;
        };
        let (Kind::Take(list), [at, x]) = (&old.kind, rest.as_slice()) else {
            return None;
        };
        let Kind::Element(p) = &list.kind else {
            return None;
        };
        let good = **f == *"set_at"
            && matches!(p[0].kind, Kind::Var(w) if w == v)
            && same(i, &p[1])
            && stays_known(i)
            && is_inside(list)
            && [&old.ty, &new.ty, inner(&p[0].ty)] == [&list.ty; 3]
            && at.ty == Ty::Int;
        good.then_some(Self { list, at, x })
    }
}
/// Whether it is an array inside of another value, and says how it stores its elements.
fn is_inside(x: &Node) -> bool {
    matches!(&x.ty, Ty::List(t) if !matches!(**t, Ty::Any | Ty::Never))
        && matches!(x.kind, Kind::Field(..) | Kind::Element(_))
}
/// The variable that has the value.
fn root(x: &Node) -> Option<usize> {
    match &x.kind {
        Kind::Var(v) => Some(*v),
        Kind::Checked(_, x) | Kind::Field(x, _) => root(x),
        Kind::Element(p) | Kind::Lookup(p, _) | Kind::AnyIndex(p) | Kind::AnyField(p) => {
            root(&p[0])
        }
        _ => None,
    }
}
/// The arrays inside of others that some steps need, and whether they change them.
fn needed<'e>(steps: &'e [Step], all: &mut Vec<(&'e Node, bool)>) {
    for (_, act) in steps {
        if let Act::SetAt(v, i, x) = act
            && let Some(inside) = Inside::of(*v, i, x)
        {
            all.push((inside.list, true))
        }
        for x in act.nodes() {
            needed_by(x, all)
        }
        for b in act.blocks() {
            needed(b, all)
        }
    }
}
fn needed_by<'e>(x: &'e Node, all: &mut Vec<(&'e Node, bool)>) {
    if let Kind::Element(p) = &x.kind
        && is_inside(&p[0])
    {
        all.push((&p[0], false))
    }
    for x in x.children() {
        needed_by(x, all)
    }
}

impl<'e> Emit<'e, '_, '_> {
    /// Writes code that does not run each time, so nothing new is known after it.
    pub(super) fn aside<T>(&mut self, code: impl FnOnce(&mut Self) -> T) -> T {
        let facts = self.facts.clone();
        let x = code(self);
        self.facts = facts;
        x
    }
    /// Whether code can find the number without an error that somebody notices.
    fn is_quiet(&self, x: &Node) -> bool {
        x.ty == Ty::Int
            && match &x.kind {
                Kind::Const(_) | Kind::Var(_) | Kind::Given(_) => true,
                _ if self.facts.find(x).is_some() => true,
                Kind::Length(a) => matches!((&a.kind, &a.ty), (Kind::Var(_), Ty::List(_))),
                Kind::Calc(op, p) => {
                    (!matches!(op, Op::Div | Op::Rem) || self.fits(*op, p))
                        && p.iter().all(|x| self.is_quiet(x))
                }
                _ => false,
            }
    }
    /// The number. Goes to `no` if there is none.
    fn quiet(&mut self, x: &'e Node, no: Block) -> V {
        if let Some(v) = self.facts.find(x) {
            return v;
        }
        let Kind::Calc(op, p) = &x.kind else {
            return self.number(x);
        };
        let [a, b] = [&p[0], &p[1]].map(|x| self.quiet(x, no));
        if self.fits(*op, p) {
            let limits = [&p[0], &p[1]].map(|x| self.facts.limits(x));
            return self.integer(*op, [a, b], limits);
        }
        let (v, over) = checked(&mut self.b, *op, a, b, None);
        let next = self.block();
        self.b.ins().brif(over, no, &[], next, &[]);
        self.enter(next);
        v
    }
    /// Whether an operator for two Ints always has an answer here.
    fn fits(&self, op: Op, p: &[Node; 2]) -> bool {
        let [a, b] = [&p[0], &p[1]].map(|x| self.facts.limits(x));
        match op {
            Op::Div | Op::Rem => !b.has(0) && (!a.has(i64::MIN) || !b.has(-1)),
            _ => Limits::of(op, a, b).1,
        }
    }
    /// Whether finding the value never fails.
    fn is_sure(&self, x: &Node) -> bool {
        if self.facts.find(x).is_some() {
            return true;
        }
        match &x.kind {
            Kind::Const(_) | Kind::Var(_) | Kind::Given(_) => true,
            Kind::Calc(op, p) => {
                let good = match (x.ty == Ty::Int, op) {
                    (true, _) => self.fits(*op, p),
                    (_, Op::Div | Op::Rem) => {
                        matches!(p[1].kind, Kind::Const(Value::F64(x)) if x != 0.)
                    }
                    _ => true,
                };
                good && p.iter().all(|x| self.is_sure(x))
            }
            Kind::Float(x) | Kind::Math(_, x) | Kind::Not(x) => self.is_sure(x),
            Kind::Compare(_, p) | Kind::And(p) | Kind::Or(p) => p.iter().all(|x| self.is_sure(x)),
            Kind::Length(a) => matches!((&a.kind, &a.ty), (Kind::Var(_), Ty::List(_))),
            _ => false,
        }
    }

    /// Whether code can look for the value of a place without an error that somebody notices.
    fn is_place(&self, x: &Node) -> bool {
        match &x.kind {
            Kind::Var(v) => matches!(self.homes[*v], Home::Value(_) | Home::Lent(_)),
            Kind::Field(a, _) => matches!(a.ty, Ty::Struct(_)) && self.is_place(a),
            Kind::Element(p) => {
                matches!(&p[0].ty, Ty::List(t) if **t == x.ty)
                    && !matches!(x.ty, Ty::Any)
                    && counted(&x.ty)
                    && self.is_place(&p[0])
                    && self.is_quiet(&p[1])
            }
            _ => false,
        }
    }
    /// Finds the value, and the blocks that it is in. Goes to `no` if it is not there.
    fn reach(&mut self, x: &'e Node, around: &mut Vec<V>, no: Block) -> Spot {
        match &x.kind {
            Kind::Var(v) => self.array(*v),
            Kind::Field(a, i) => {
                let Ty::Struct(id) = a.ty else {
                    unreachable!("only structs have fields")
                };
                let s = self.reach(a, around, no);
                around.push(self.word(s));
                self.field_of(s, id, *i)
            }
            Kind::Element(p) => {
                let list = self.reach(&p[0], around, no);
                let block = self.word(list);
                around.push(block);
                let [data, seen] = match p[0].kind {
                    Kind::Var(v) if let Some(all) = self.elements_seen(v) => all,
                    _ => {
                        let all = self.elements(block, &x.ty);
                        [all.data, all.seen]
                    }
                };
                let i = self.quiet(&p[1], no);
                let inside = self.b.ins().icmp(IntCC::UnsignedLessThan, i, seen);
                let next = self.block();
                self.b.ins().brif(inside, next, &[], no, &[]);
                self.enter(next);
                Spot::At(self.place(data, i, &x.ty), 0)
            }
            _ => unreachable!("{x:?} is no place"),
        }
    }
    /// Looks at an array inside of something else.
    fn peek(&mut self, x: &'e Node, row: Row) {
        let (no, done) = (self.cold(), self.block());
        if self.is_place(x) {
            self.aside(|e| {
                let mut around = vec![];
                let s = e.reach(x, &mut around, no);
                let block = e.word(s);
                around.push(block);
                let elem = inner(&x.ty);
                let all = e.elements(block, elem);
                e.b.def_var(row.data, all.data);
                e.b.def_var(row.seen, all.seen);
                let Some(mine) = row.mine else { return };
                // Nobody has less than one owner.
                let owners = around.into_iter().map(|p| e.b.ins().load(I64, FLAGS, p, 0));
                let owners: Vec<_> = owners.collect();
                let owners = owners.into_iter().reduce(|a, b| e.b.ins().bor(a, b));
                let owners = owners.expect("it is in a block");
                let alone = e.b.ins().icmp_imm_u(IntCC::Equal, owners, 1);
                let good = e.if_plain(alone, all.how, elem);
                let zero = e.int(0);
                let count = e.b.ins().select(good, all.len, zero);
                e.b.def_var(mine, count)
            });
            self.go(done)
        } else {
            self.go(no)
        }
        self.enter(no);
        for x in [Some(row.data), Some(row.seen), row.mine].iter().flatten() {
            let zero = self.int(0);
            self.b.def_var(*x, zero)
        }
        self.go(done);
        self.enter(done)
    }
    fn new_row(&mut self, x: &'e Node, changes: bool) -> Row {
        let mut new = || self.b.declare_var(I64);
        let row = Row {
            data: new(),
            seen: new(),
            mine: changes.then(new),
        };
        self.peek(x, row);
        self.facts.add_row(x, row);
        row
    }
    /// Before the first round of a loop: looks at the arrays that it needs in all of them.
    /// `news` are the variables that change in the loop, and `v` is new in each round.
    pub(super) fn look_ahead(
        &mut self,
        news: &[(usize, New)],
        v: Option<usize>,
        condition: Option<&'e Node>,
        b: &'e [Step],
    ) {
        let mut all = vec![];
        if let Some(x) = condition {
            needed_by(x, &mut all)
        }
        needed(b, &mut all);
        // One that changes comes first, because its registers are good for all.
        all.sort_by_key(|(_, changes)| !changes);
        for (x, changes) in all {
            let moves = |(v, new): &(usize, New)| !matches!(new, New::Inside) && mentions(x, *v);
            if self.facts.row(x, changes).is_none()
                && !v.is_some_and(|v| mentions(x, v))
                && !news.iter().any(moves)
                && self.is_place(x)
                && self.facts.has_room()
            {
                self.new_row(x, changes);
            }
        }
    }

    /// The arrays inside of the value of a variable.
    fn rows_of(&self, v: usize) -> Vec<(&'e Node, Row)> {
        let all = self.facts.rows().iter();
        all.filter(|(x, _)| root(x) == Some(v)).copied().collect()
    }
    /// Somebody gets the array of a variable, or one that is in it, and may keep it.
    pub(super) fn lend_rows(&mut self, v: usize) {
        for (_, row) in self.rows_of(v) {
            if let Some(mine) = row.mine {
                let zero = self.int(0);
                self.b.def_var(mine, zero)
            }
        }
    }
    /// The same for the value of an element.
    pub(super) fn lend_element(&mut self, p: &[Node; 2]) {
        if let Kind::Var(v) = p[0].kind {
            self.lend_rows(v)
        }
    }
    /// Something goes away that the variable has.
    pub(super) fn lose_rows(&mut self, x: &Node) {
        let Some(v) = root(x) else { return };
        self.lend_rows(v);
        for (_, row) in self.rows_of(v) {
            let zero = self.int(0);
            self.b.def_var(row.seen, zero)
        }
    }
    /// The array inside of another value, found the long way.
    fn found_again(&mut self, x: &'e Node) -> Spot {
        self.aside(|e| match &x.kind {
            Kind::Element(p) if let Kind::Var(v) = p[0].kind => {
                let i = e.number(&p[1]);
                let c = Spot::Cell(e.cell());
                let (list, out) = (e.array(v), e.address(c));
                let ok = e.element_outside(list, i, out);
                e.must(ok);
                c
            }
            _ => e.seen(x),
        })
    }
    /// An error about the array comes before those of what is found after it.
    fn array_first(&mut self, x: &'e Node, row: Row, later: &[&Node]) {
        if later.iter().all(|x| self.is_sure(x)) {
            return;
        }
        let seen = self.b.use_var(row.seen);
        let (none, next) = (self.cold(), self.block());
        self.b.ins().brif(seen, next, &[], none, &[]);
        self.enter(none);
        self.found_again(x);
        self.go(next);
        self.enter(next)
    }
    /// An element of an array inside of something else. None: nothing is known about the array.
    pub(super) fn element_inside(&mut self, p: &'e [Node; 2], ty: &Ty) -> Option<Got> {
        let (list, i) = (&p[0], &p[1]);
        let row = self.facts.row(list, false)?;
        self.array_first(list, row, &[i]);
        let i = self.number(i);
        self.row_agrees(list, row);
        let seen = self.b.use_var(row.seen);
        let good = self.b.ins().icmp(IntCC::UnsignedLessThan, i, seen);
        let data = self.b.use_var(row.data);
        Some(self.element_of(good, data, i, ty, |e, out| {
            let list = e.found_again(list);
            e.element_outside(list, i, out)
        }))
    }
    /// Changes an element inside of the array at `i` in the array of a variable.
    pub(super) fn set_inside(&mut self, v: usize, i: &'e Node, new: Inside<'e>) {
        let Inside { list, at, x } = new;
        // It is known from here on, so code can look for the array.
        let i = self.number(i);
        let row = self.facts.row(list, true);
        let row = row.unwrap_or_else(|| self.new_row(list, true));
        self.array_first(list, row, &[at, x]);
        let at = self.number(at);
        let words = self.taken(x);
        self.row_agrees(list, row);
        let (fast, slow, done) = (self.block(), self.cold(), self.block());
        let c = self.cell();
        let mine = self.b.use_var(row.mine.expect("it changes"));
        let good = self.b.ins().icmp(IntCC::UnsignedLessThan, at, mine);
        self.b.ins().brif(good, fast, &[], slow, &[]);
        self.enter(fast);
        let data = self.b.use_var(row.data);
        self.replace(data, at, words, inner(&list.ty), c);
        self.go(done);
        self.enter(slow);
        self.write(words, Spot::Cell(c));
        let has_owner = counted(&x.ty);
        if has_owner {
            self.own(c, &x.ty)
        }
        let to = self.variable(v);
        let args = [
            self.ctx(),
            self.address(to),
            i,
            at,
            self.address(Spot::Cell(c)),
            self.int(self.line as i64),
        ];
        let ok = self.ask(support::set_inside as *const (), &args);
        self.must(ok);
        if has_owner {
            self.disown(c)
        }
        // There may be copies now.
        self.refresh(v);
        for (x, row) in self.rows_of(v) {
            self.peek(x, row)
        }
        self.go(done);
        self.enter(done);
        self.facts.change_inside(v)
    }
    /// Tests look at the array once more each time when the registers are used.
    #[cfg(test)]
    fn row_agrees(&mut self, x: &'e Node, row: Row) {
        if !self.is_place(x) {
            return;
        }
        let mut new = || self.b.declare_var(I64);
        let now = Row {
            data: new(),
            seen: new(),
            mine: row.mine.map(|_| new()),
        };
        self.peek(x, now);
        let mut args = vec![];
        for (known, new) in [
            (Some(row.data), Some(now.data)),
            (Some(row.seen), Some(now.seen)),
            (row.mine, now.mine),
        ] {
            for x in [known, new] {
                args.push(match x {
                    Some(x) => self.b.use_var(x),
                    None => self.int(0),
                })
            }
        }
        self.outside(support::row_agrees as *const (), &args, None);
    }
    #[cfg(not(test))]
    fn row_agrees(&mut self, _: &'e Node, _: Row) {}
}
