// Calls of other units.
//
// For a call the code puts most of its registers into memory, gives the arguments to another
// function and then looks whether that worked. A short function does less than that itself. So
// it gets no code of its own, but is written out in place of each of its calls. Its parameters
// are then the registers that have the arguments already, and it uses the views of arrays that
// the code around it has.
//
// Nobody may notice that. An error inside says the same about the way it came, and the depth
// of calls counts as before.
use super::{views::View, *};
use crate::uses::{self, Keeps, Uses};

/// What is known about all units before code for one of them is written.
pub(super) struct Plan {
    /// All that the first one needs, each after those that it calls.
    pub(super) order: Vec<usize>,
    /// Whether one of them may call itself, maybe through others.
    pub(super) again: bool,
    pub(super) keeps: Keeps,
    /// By unit and variable.
    pub(super) uses: Vec<Vec<Uses>>,
    /// Which units are written out in place of their calls.
    pub(super) short: Vec<bool>,
    /// By unit and variable: whether it has the fields of its struct in registers.
    pub(super) apart: Vec<Vec<bool>>,
}
impl Plan {
    /// The most nodes of a short function, together with the short ones that it calls.
    const LENGTH: usize = 60;
    /// The same for a function with only one call.
    const ONCE: usize = 200;
    /// How many nodes all copies of one function may have.
    const COPIES: usize = 400;
    pub(super) fn new(units: &[&Unit], types: &Types) -> Self {
        let mut found = Order {
            units,
            open: vec![],
            seen: vec![false; units.len()],
            again: vec![false; units.len()],
            order: vec![],
        };
        found.visit(0);
        let Order { again, order, .. } = found;
        let calls = |u: usize| {
            let mut all = vec![];
            called(&units[u].body, &mut all);
            all
        };
        let mut sizes = vec![0; units.len()];
        let mut short = vec![false; units.len()];
        for &u in &order {
            let unit = units[u];
            let inside = calls(u).into_iter().filter(|v| short[*v]);
            sizes[u] = size(&unit.body) + inside.map(|v| sizes[v]).sum::<usize>();
            short[u] = u != 0 && !again[u] && sizes[u] <= Self::ONCE && unit.result != Ty::Never;
        }
        // By those that call them.
        let mut copies = vec![0; units.len()];
        for &u in order.iter().rev() {
            let is_short = sizes[u] <= Self::LENGTH && !has_loop(&units[u].body);
            short[u] &= copies[u] == 1 || is_short && copies[u] * sizes[u] <= Self::COPIES;
            let more = if short[u] { copies[u] } else { 1 };
            for v in calls(u) {
                copies[v] += more
            }
        }
        let keeps = uses::keeps(units);
        let mut uses = vec![vec![]; units.len()];
        for &u in &order {
            uses[u] = uses::uses(units[u], &keeps, |v| short[v].then(|| &*uses[v]))
        }
        let mut apart = vec![vec![]; units.len()];
        for &u in &order {
            apart[u] = apart::find(u, units, &short, &apart, types)
        }
        Self {
            again: again.contains(&true),
            order,
            keeps,
            uses,
            short,
            apart,
        }
    }
}
struct Order<'u> {
    units: &'u [&'u Unit],
    /// The units that the way here goes through.
    open: Vec<usize>,
    seen: Vec<bool>,
    /// Whether the function may come again before the unit ends, maybe for other types.
    again: Vec<bool>,
    order: Vec<usize>,
}
impl Order<'_> {
    fn visit(&mut self, u: usize) {
        let name = &self.units[u].name;
        let same = |v: &usize| self.units[*v].name == *name;
        if let Some(i) = self.open.iter().position(same) {
            self.again[u] = true;
            for v in &self.open[i..] {
                self.again[*v] = true
            }
        }
        if std::mem::replace(&mut self.seen[u], true) {
            return;
        }
        self.open.push(u);
        let mut next = vec![];
        called(&self.units[u].body, &mut next);
        for v in next {
            self.visit(v)
        }
        self.open.pop();
        self.order.push(u)
    }
}
/// How many statements and expressions there are.
fn size(steps: &[Step]) -> usize {
    fn inside(x: &Node) -> usize {
        1 + x.children().into_iter().map(inside).sum::<usize>()
    }
    let all = steps.iter().map(|(_, act)| {
        let nodes = act.nodes().into_iter().map(inside).sum::<usize>();
        1 + nodes + act.blocks().into_iter().map(|b| size(b)).sum::<usize>()
    });
    all.sum()
}
fn has_loop(steps: &[Step]) -> bool {
    steps.iter().any(|(_, act)| {
        let is_loop = matches!(
            act,
            Act::While(..) | Act::For(..) | Act::Each(..) | Act::Rows(..)
        );
        is_loop || act.blocks().into_iter().any(|b| has_loop(b))
    })
}

/// An argument that is ready for the call.
pub(super) enum Passed {
    Number(V),
    /// The fields of a struct.
    Apart(Vec<V>),
    /// The unit looks at it there. Maybe it is the value of this variable.
    Lent(Spot, Option<usize>),
    /// The unit takes it, from a cell of its own.
    Own(usize),
    Last(Source),
    Shared(Spot),
}
/// A function that is written out in place of a call.
#[derive(Clone, Copy)]
pub(super) struct Within {
    pub(super) back: Back,
    /// What was there before its variables, and stays.
    pub(super) live: Option<usize>,
    /// Whether it ever gives an answer.
    pub(super) reached: bool,
}
/// Where the code goes on after the function.
#[derive(Clone, Copy)]
pub(super) enum Back {
    /// With the answer, if it is a number.
    One(Block),
    /// With the fields of a struct.
    Apart(Block),
    /// For true and for false. All values above this end before that.
    Two([Block; 2], Option<usize>),
}

impl<'e> Emit<'e, '_, '_> {
    /// Fails if this is one call too many.
    fn go_deeper(&mut self) {
        self.stops();
        if self.facts.goes_deeper(self.level) {
            return;
        }
        let most = fast::DEEPEST as i64 - self.level;
        let deep = self
            .b
            .ins()
            .icmp_imm_s(IntCC::SignedGreaterThanOrEqual, self.depth, most);
        self.fault_if(deep, fault::DEEP)
    }
    /// How many calls there are around a function that is called here.
    pub(super) fn deeper(&mut self, more: i64) -> V {
        self.b.ins().iadd_imm_s(self.depth, self.level + more)
    }
    pub(super) fn arguments(
        &mut self,
        u: usize,
        args: &'e [Node],
        checks: &[Option<Rc<str>>],
    ) -> Vec<Passed> {
        let unit = &self.program.units[u].unit;
        let mut passed = vec![];
        for (i, (x, t)) in args.iter().zip(&unit.args).enumerate() {
            passed.push(if register(t).is_some() && checks[i].is_none() {
                Passed::Number(self.number(x))
            } else if self.plan.short[u]
                && self.plan.apart[u][i]
                && checks[i].is_none()
                && x.ty == *t
                && self.is_apart(x)
            {
                Passed::Apart(self.parts(x, &x.ty))
            } else if !self.plan.keeps[u][i] {
                let var = match x.kind {
                    Kind::Var(v) => Some(v),
                    _ => None,
                };
                // What it gives may be a part of this.
                if let Some(v) = var
                    && counted(&unit.result)
                {
                    self.lend_rows(v)
                }
                Passed::Lent(self.seen(x), var)
            } else if !unit.takes[i] {
                Passed::Lent(self.value(x), None)
            } else if let Kind::Take(place) = &x.kind
                && !self.is_apart(x)
            {
                Passed::Last(self.source(place))
            } else {
                match self.eval(x, None) {
                    Got::Own(c) => Passed::Own(c),
                    got => Passed::Shared(self.settle(got, &x.ty)),
                }
            })
        }
        self.go_deeper();
        for (x, t) in passed.iter().zip(checks) {
            let Some(t) = t else { continue };
            match x {
                Passed::Number(_) | Passed::Apart(_) => {}
                Passed::Lent(s, _) | Passed::Shared(s) => self.check(*s, t),
                Passed::Own(c) => self.check(Spot::Cell(*c), t),
                Passed::Last(from) => self.check(from.at, t),
            }
        }
        passed
    }
    /// Where the unit finds an argument, and the cell if the value there is its own. Nobody
    /// ends that value if the program fails now.
    fn home(&mut self, x: Passed, a: &Node, t: &Ty) -> (Home, Option<usize>) {
        let words = match x {
            Passed::Number(x) => return (Home::Fixed(x), None),
            Passed::Apart(parts) => return (self.new_room(&parts), None),
            Passed::Lent(s, _) => {
                let home = match register(t) {
                    Some(r) => Home::Fixed(self.load(r, s, 8)),
                    None if *t == Ty::Unit => Home::Nothing,
                    None => Home::Value(s),
                };
                return (home, None);
            }
            // What is left in a variable must have its type.
            Passed::Last(Source {
                at,
                around,
                real: None,
            }) if around.is_empty() && (*t != Ty::Any || a.ty == Ty::Any) => {
                return (Home::Value(at), None);
            }
            Passed::Own(c) => {
                self.disown(c);
                return (Home::Value(Spot::Cell(c)), Some(c));
            }
            Passed::Last(from) => self.take(&from, &a.ty),
            Passed::Shared(s) => {
                let words = self.words(s, &a.ty);
                self.share(words, &a.ty);
                words
            }
        };
        let c = self.cell();
        self.write(words, Spot::Cell(c));
        (Home::Value(Spot::Cell(c)), Some(c))
    }
    pub(super) fn call_unit(
        &mut self,
        u: usize,
        args: &'e [Node],
        checks: &[Option<Rc<str>>],
        to: Option<Spot>,
    ) -> Got {
        let unit = &self.program.units[u].unit;
        let passed = self.arguments(u, args, checks);
        if self.plan.short[u] {
            let done = self.block();
            let answer = register(&unit.result).map(|r| self.b.append_block_param(done, r));
            let place = counted(&unit.result).then(|| self.result(to));
            let out = place.map(|(s, _)| s);
            self.open = self.write_out(u, passed, args, Back::One(done), out);
            self.enter(done);
            return match place {
                Some(place) => self.got(place, &unit.result),
                None => answer.map_or(Got::Nothing, Got::Number),
            };
        }
        // All arguments are there, so nobody needs their old places any more.
        let mut words = vec![];
        for ((x, a), t) in passed.into_iter().zip(args).zip(&unit.args) {
            let (home, own) = self.home(x, a, t);
            if let Some(c) = own {
                self.own(c, t)
            }
            match home {
                Home::Fixed(x) => words.push(x),
                Home::Value(s) => words.push(self.address(s)),
                _ => {}
            }
        }
        let place = counted(&unit.result).then(|| self.result(to));
        if let Some((s, _)) = place {
            words.push(self.address(s))
        }
        words.push(self.deeper(1));
        let id = self.ids[u].expect("the unit has a function");
        let (module, b) = (&mut *self.module, &mut self.b);
        let new = || module.declare_func_in_func(id, b.func);
        let f = *self.called.entry(u).or_insert_with(new);
        let call = self.b.ins().call(f, &words);
        let results = self.b.inst_results(call).to_vec();
        let (next, bad) = (self.block(), self.cold());
        self.b.ins().brif(results[0], next, &[], bad, &[]);
        self.enter(bad);
        self.came_through(self.line, u);
        let end = self.end(self.live);
        self.go(end);
        self.enter(next);
        match place {
            Some(place) => self.got(place, &unit.result),
            None if unit.result == Ty::Never => {
                self.dead();
                Got::Nothing
            }
            None => results.get(1).map_or(Got::Nothing, |&x| Got::Number(x)),
        }
    }
    /// The error came out of a function that was called in this line.
    pub(super) fn came_through(&mut self, line: usize, u: usize) {
        let own = self.program.function(&self.program.units[u].unit.name);
        let own = own.clone();
        let at = std::ptr::from_ref(&*own).expose_provenance();
        self.shared.kept.keep(own);
        let args = [self.ctx(), self.int(line as i64), self.int(at as i64)];
        self.outside(support::passed as *const (), &args, None);
    }
    /// Goes to one of two blocks, as the answer of a short function says.
    pub(super) fn branch_out(
        &mut self,
        u: usize,
        args: &'e [Node],
        checks: &[Option<Rc<str>>],
        to: [Block; 2],
    ) {
        let (mark, open) = (self.mark(), self.open);
        let passed = self.arguments(u, args, checks);
        self.write_out(u, passed, args, Back::Two(to, mark.0), None);
        (self.live, self.used) = mark;
        self.open = open
    }
    /// The code of a unit in place of a call. Says whether the program goes on after it.
    pub(super) fn write_out(
        &mut self,
        u: usize,
        passed: Vec<Passed>,
        args: &'e [Node],
        back: Back,
        out: Option<Spot>,
    ) -> bool {
        let unit = &self.program.units[u].unit;
        let mut homes = vec![Home::Nothing; unit.vars.len()];
        let mut views = vec![None; unit.vars.len()];
        let mut facts = self.facts.inside(unit.vars.len());
        let mut own = vec![];
        for (i, ((x, a), t)) in passed.into_iter().zip(args).zip(&unit.args).enumerate() {
            if *t == Ty::Int {
                facts.set(i, self.facts.limits(a))
            }
            if let Passed::Lent(_, Some(v)) = x
                && self.unit.vars[v].ty == *t
            {
                views[i] = self.views[v].map(View::only_seen)
            }
            let (home, cell) = self.home(x, a, t);
            homes[i] = home;
            own.extend(cell.map(|c| (c, t)))
        }
        let (live, used, line) = (self.live, self.used, self.line);
        self.keep(What::Called(line, u), None);
        let within = Within {
            back,
            live: self.live,
            reached: false,
        };
        for (c, t) in own {
            self.own(c, t)
        }
        let outer = (
            std::mem::replace(&mut self.unit, unit),
            std::mem::replace(&mut self.uses, &self.plan.uses[u]),
            std::mem::replace(&mut self.apart, &self.plan.apart[u]),
            std::mem::replace(&mut self.homes, homes),
            std::mem::replace(&mut self.views, views),
            std::mem::replace(&mut self.facts, facts),
            std::mem::replace(&mut self.out, out),
            self.frame.take(),
            self.within.replace(within),
        );
        self.level += 1;
        for i in 0..unit.args.len() {
            if self.views[i].is_none() && matches!(self.homes[i], Home::Value(_)) {
                self.view(i)
            }
        }
        self.function_body();
        let reached = self.within.is_some_and(|w| w.reached);
        self.level -= 1;
        (
            self.unit,
            self.uses,
            self.apart,
            self.homes,
            self.views,
            self.facts,
            self.out,
            self.frame,
            self.within,
        ) = outer;
        (self.live, self.used, self.line) = (live, used, line);
        reached
    }
    /// All statements of a function, and its end.
    pub(super) fn function_body(&mut self) {
        self.steps(&self.unit.body);
        if self.open {
            self.answer(Got::Nothing, &Ty::Unit)
        }
        self.b.ins().trap(TrapCode::unwrap_user(1));
    }
    /// Goes on after a function that is written out here.
    pub(super) fn go_back(&mut self, x: Option<V>) {
        let Some(within) = &mut self.within else {
            unreachable!("it is in place of a call")
        };
        within.reached = true;
        match within.back {
            Back::One(done) => {
                let x = x.map(Into::into);
                self.b.ins().jump(done, x.as_slice());
            }
            Back::Apart(done) => {
                let parts = self.no_parts(&self.unit.result);
                let parts: Vec<_> = parts.into_iter().map(Into::into).collect();
                self.b.ins().jump(done, &parts);
            }
            Back::Two([yes, no], live) => {
                let x = x.expect("a Bool");
                self.drop_to(live);
                self.b.ins().brif(x, yes, &[], no, &[]);
            }
        }
    }
    /// `return` with a Bool that only says where the program goes on. False: it says more.
    pub(super) fn give_way(&mut self, x: &'e Node) -> bool {
        let Some(Within {
            back: Back::Two(to, live),
            ..
        }) = self.within
        else {
            return false;
        };
        if x.ty != Ty::Bool {
            return false;
        }
        let from = [self.block(), self.block()];
        self.branch(x, from[0], from[1]);
        for (from, to) in from.into_iter().zip(to) {
            self.enter(from);
            self.drop_to(live);
            self.go(to)
        }
        self.closed();
        true
    }
    /// Whether the value of a cell belongs to this function, and not to one around it.
    pub(super) fn ends_here(&self, cell: usize) -> bool {
        let until = self.within.and_then(|w| w.live);
        let mut at = self.live;
        while at != until {
            let Some(i) = at else { return false };
            let Live { what, under, .. } = &self.lives[i];
            if matches!(what, What::Value(c, _) if *c == cell) {
                return true;
            }
            at = *under
        }
        false
    }
}
