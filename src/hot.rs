// Loops and functions with any values, as machine code once they have run for a while. For
// those that only work with numbers `jit` has something better.
use super::*;
use crate::{
    code::{Look, Program, Root, SOURCE, Through, Ty, Types},
    jit::{ANSWER, DONE, Jit, engine::Shared},
    support::Ctx,
};
use std::{
    cell::{Cell, RefCell},
    mem::MaybeUninit,
    ops::Range,
    time::Instant,
};

/// (variables around the loop and a place for its answer, first round, end, depth) -> DONE,
/// FAILED or ANSWER.
type LoopEntry = unsafe extern "C" fn(*mut Value, i64, i64, i64) -> i64;
/// (arguments, place for the answer, depth) -> 0 when it failed. The code may take arguments
/// away, and then leaves empty values there.
type CallEntry = unsafe extern "C" fn(*mut Value, *mut Value, i64) -> i64;

/// Nodes of the program after which code is worth making. The interpreter takes about half as
/// long for them, because most programs that come this far go on for longer.
pub const HOT: u64 = 20_000;
/// Values in arrays that may always be looked at to find their types.
const FEW: u64 = 64;
/// Rounds taken for a loop inside, whose number is not known.
const ROUNDS: u64 = 32;
/// Of one loop or function, for values of other types. One more takes any elements.
const MOST_FORMS: usize = 4;

/// Notices copies of large values. Code often changes them where they are, so it is worth
/// making sooner then.
pub struct Copies(u64);
impl Copies {
    pub fn new() -> Self {
        Self(copied())
    }
    /// The work for them since the last time, or 0 until it is worth looking for code again.
    #[inline(always)]
    pub fn much(&mut self) -> u64 {
        let all = copied();
        let new = all - self.0;
        if new < HOT / 8 {
            return 0;
        }
        self.0 = all;
        new
    }
}
/// What the code for all loops and functions shares.
#[derive(Default)]
pub struct Hot {
    types: Types,
    shared: Option<Shared>,
    /// By the number of the loop.
    loops: Vec<Option<Rc<Warm<LoopForm>>>>,
    /// Loops and functions.
    #[cfg(test)]
    pub made: [usize; 2],
    #[cfg(test)]
    pub only_functions: bool,
}
/// How much a loop or function has run, and its code.
struct Warm<F> {
    /// About how many nodes one round or call takes.
    weight: u64,
    work: Cell<u64>,
    /// The work after which code is worth making. None: it cannot be made.
    limit: Cell<Option<u64>>,
    /// How often the code was looked for.
    asked: Cell<u32>,
    /// The nanoseconds that it took the last time when finding the types was much work.
    took: Cell<u64>,
    /// How many calls of the function the interpreter is in, and all copies up to the last
    /// time that they were counted for it.
    inside: Cell<(u32, u64)>,
    forms: RefCell<Vec<Rc<F>>>,
}
struct LoopForm {
    /// The variables around the loop, in the order in which the code has them.
    around: Vec<(Word, Ty)>,
    code: LoopEntry,
    room: jit::Room,
}
/// The code of a loop, and who wants to know how long it takes, if anybody does.
type Found = (Rc<LoopForm>, Option<Rc<Warm<LoopForm>>>);
struct CallForm {
    /// The types of the arguments, and whether the program says them.
    args: Vec<(Ty, bool)>,
    /// Whether the answer always has the type that the program says.
    good: bool,
    code: CallEntry,
    room: jit::Room,
}
/// A function of the program.
pub struct Own {
    pub f: Rc<Function>,
    name: Rc<str>,
    warm: Warm<CallForm>,
}
impl Own {
    pub fn new(name: &str, f: &Rc<Function>, limit: Option<u64>) -> Self {
        Self {
            f: f.clone(),
            name: shared(name),
            warm: Warm::new(weight(&f.2), limit),
        }
    }
    pub fn name(&self) -> &str {
        &self.name
    }
}
impl<F> Warm<F> {
    fn new(weight: u64, limit: Option<u64>) -> Self {
        Self {
            weight: weight.max(1),
            work: Cell::new(0),
            limit: Cell::new(limit),
            asked: Cell::new(0),
            took: Cell::new(0),
            inside: Cell::default(),
            forms: RefCell::default(),
        }
    }
    fn add(&self, work: u64) {
        self.work.set(self.work.get().saturating_add(work))
    }
    /// Begins a call. Copies since the last one that began or ended are work of the function
    /// if it is still inside of another.
    #[inline(always)]
    fn enter(&self) {
        let (calls, seen) = self.inside.get();
        let all = copied();
        if calls > 0 {
            self.add(all - seen)
        }
        self.inside.set((calls + 1, all))
    }
    #[inline(always)]
    fn leave(&self) {
        let (calls, seen) = self.inside.get();
        let all = copied();
        self.add(all - seen);
        self.inside.set((calls - 1, all))
    }
    /// Counts rounds or calls, and says whether there were enough.
    #[inline(always)]
    fn hot(&self, rounds: u64) -> bool {
        self.add(self.weight.saturating_mul(rounds));
        self.limit
            .get()
            .is_some_and(|limit| self.work.get() >= limit)
    }
    /// The rounds after which there will be enough.
    fn wait(&self) -> i64 {
        match self.limit.get() {
            Some(limit) => (limit.saturating_sub(self.work.get()) / self.weight) as i64,
            None => i64::MAX,
        }
    }
    /// How many values in arrays may be looked at to find their types: about as many as the
    /// rounds to come will use, or as take less time than the code took before. The first few
    /// times it may be more.
    fn most(&self, rounds: u64) -> usize {
        let asked = self.asked.get();
        self.asked.set(asked.saturating_add(1));
        let most = match asked {
            0..8 => 1 << 18,
            _ => (self.took.get() / 2).max(FEW),
        };
        usize::try_from(rounds.saturating_mul(8).max(most)).unwrap_or(usize::MAX)
    }
    /// Finds out how long the code takes.
    fn timed<T>(&self, run: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let answer = run();
        let took = u64::try_from(start.elapsed().as_nanos());
        self.took.set(took.unwrap_or(u64::MAX));
        answer
    }
}
/// The first code that fits, and whether it was much work to find that out.
fn first<F>(
    forms: &[Rc<F>],
    most: usize,
    fits: impl Fn(&F, &mut usize) -> bool,
) -> Option<(Rc<F>, bool)> {
    let mut looked = 0;
    let form = forms.iter().find(|form| {
        let mut left = most;
        let good = fits(form, &mut left);
        looked = looked.max(most - left);
        good
    });
    Some((form?.clone(), looked >= FEW as usize))
}
impl Hot {
    /// Forgets the code, because names may mean something else now.
    pub fn clear(&mut self) {
        self.loops.clear()
    }
    pub fn wait(&self, id: Loop) -> i64 {
        let warm = self.loops.get(id.0).and_then(Option::as_ref);
        warm.map_or(0, |w| w.wait())
    }
    pub fn note(&self, id: Loop, rounds: u64) {
        if let Some(Some(warm)) = self.loops.get(id.0) {
            warm.hot(rounds);
        }
    }
    pub fn copied(&mut self, id: Loop, work: u64, body: &Block, limit: Option<u64>) {
        self.warm(id, || weight(body), limit).add(work)
    }
    fn warm(
        &mut self,
        id: Loop,
        weight: impl FnOnce() -> u64,
        limit: Option<u64>,
    ) -> Rc<Warm<LoopForm>> {
        if self.loops.len() <= id.0 {
            self.loops.resize_with(id.0 + 1, || None)
        }
        let new = || Rc::new(Warm::new(weight(), limit));
        self.loops[id.0].get_or_insert_with(new).clone()
    }
}
/// About how many nodes of the program one run of a block takes.
fn weight(b: &Block) -> u64 {
    fn expr(e: &Expr) -> u64 {
        1 + match e {
            Expr::Lit(_) | Expr::Name(_) => 0,
            Expr::Not(a) | Expr::Field(a, _) | Expr::Named(_, a) => expr(a),
            Expr::Binary(_, a, b) | Expr::Index(a, b) => expr(a) + expr(b),
            Expr::Array(v) | Expr::Call(_, v) | Expr::Fn(_, v) => v.iter().map(expr).sum(),
            Expr::Apply(f, _, v) => expr(f) + v.iter().map(expr).sum::<u64>(),
            Expr::Dict(v) => v.iter().map(|(_, e)| expr(e)).sum(),
        }
    }
    let inside = |e: &Expr, b| (expr(e) + weight(b)).saturating_mul(ROUNDS);
    b.iter().fold(0, |sum: u64, (_, s)| {
        sum.saturating_add(match s {
            Stmt::Import(_) | Stmt::Struct(..) | Stmt::Def(..) => 0,
            Stmt::Bind(.., e) | Stmt::Set(_, e) | Stmt::Return(e) | Stmt::Eval(e) => expr(e),
            Stmt::If(c, yes, no) => expr(c).saturating_add(weight(yes).max(weight(no))),
            Stmt::While(_, c, b) => inside(c, b),
            Stmt::Each(_, _, e, b) => inside(e, b),
            Stmt::For(_, _, a, z, b) => expr(a) + inside(z, b),
            Stmt::Break | Stmt::Continue => 1,
        })
    })
}

impl Vm {
    /// Runs the rounds of a `for` loop, when they are worth making code for it.
    // Out of line, because growing the main interpreter function slows every program.
    #[inline(never)]
    pub fn hot_loop(
        &mut self,
        id: Loop,
        input: &Rc<str>,
        range: Range<i64>,
        source: Option<&Rc<Buffer>>,
        body: &Block,
    ) -> Fast {
        let from = range.start;
        let rounds = range.end.saturating_sub(from).max(0) as u64;
        let list = source.map(|b| Value::Array(b.clone()));
        let through = match &list {
            Some(x) => Through::List(input, x),
            None => Through::Range(input),
        };
        match self.loop_code(id, through, rounds, body) {
            Ok(form) => self.run_loop(&form, list, range),
            Err(_) => Fast::From(from),
        }
    }
    /// The same for the rest of a `while` loop. Otherwise the number of rounds after which
    /// to ask again.
    #[inline(never)]
    pub fn hot_while(&mut self, id: Loop, condition: &Expr, body: &Block) -> Fast {
        match self.loop_code(id, Through::While(condition), 0, body) {
            Ok(form) => self.run_loop(&form, None, 0..0),
            Err(wait) => Fast::From(wait),
        }
    }
    /// Runs a block for every row of a CSV file, after a while as machine code.
    #[inline(never)]
    pub fn each_row(
        &mut self,
        id: Loop,
        input: &Rc<str>,
        mut rows: data::Rows,
        body: &Block,
    ) -> R<Flow> {
        // Counts on from earlier runs of the same loop.
        let mut wait = self.jit.borrow().hot.wait(id);
        let (mut rounds, mut copies) = (0, Copies::new());
        loop {
            let much = copies.much();
            if rounds == wait || much > 0 {
                self.jit.borrow().hot.note(id, rounds as u64);
                self.jit.borrow_mut().copied(id, much, body);
                match self.loop_code(id, Through::Rows(input), 0, body) {
                    Ok(form) => {
                        // SAFETY: nothing else uses the context now.
                        unsafe { (*self.context()).rows.push(rows) }
                        return match self.run_loop(&form, None, 0..0) {
                            Fast::Answer(x) => Ok(Flow::Return(x)),
                            Fast::Failed(e) => Err(e),
                            Fast::Done | Fast::From(_) => Ok(Flow::Next),
                        };
                    }
                    Err(more) => (rounds, wait) = (0, more),
                }
            }
            let Some(row) = rows.next() else { break };
            match self.round(input, row?, body)? {
                Flow::Next | Flow::Continue => {}
                Flow::Break => break,
                done => return Ok(done),
            }
            rounds += 1
        }
        self.jit.borrow().hot.note(id, rounds as u64);
        Ok(Flow::Next)
    }
    fn loop_code(
        &self,
        id: Loop,
        through: Through,
        rounds: u64,
        body: &Block,
    ) -> Result<Found, i64> {
        let mut jit = self.jit.borrow_mut();
        let limit = jit.loop_limit();
        let warm = jit.hot.warm(id, || weight(body), limit);
        drop(jit);
        if !warm.hot(rounds) {
            return Err(warm.wait().max(1));
        }
        let list = match through {
            Through::List(_, x) => Some(x),
            _ => None,
        };
        let most = warm.most(rounds);
        if let Some((form, much)) = self.known_loop(&warm, list, most) {
            if !form.room.is_there(self) {
                return Err(i64::MAX);
            }
            return Ok((form, much.then_some(warm)));
        }
        let count = warm.forms.borrow().len();
        if count > MOST_FORMS {
            return Err(i64::MAX);
        }
        let look = Look {
            most,
            general: count == MOST_FORMS,
            lasting: self.depth == 0 && !self.ends,
        };
        match self.new_loop(through, body, look) {
            Some(form) => {
                let form = Rc::new(form);
                warm.forms.borrow_mut().push(form.clone());
                if !form.room.is_there(self) {
                    return Err(i64::MAX);
                }
                Ok((form, Some(warm)))
            }
            None => {
                warm.limit.set(None);
                Err(i64::MAX)
            }
        }
    }
    /// Code that was made for variables like those that are there now.
    fn known_loop(
        &self,
        warm: &Warm<LoopForm>,
        list: Option<&Value>,
        most: usize,
    ) -> Option<(Rc<LoopForm>, bool)> {
        let jit = self.jit.borrow();
        first(&warm.forms.borrow(), most, |form, left| {
            form.around.iter().all(|(n, ty)| {
                let x = match list {
                    Some(x) if **n == *SOURCE => Some(x),
                    _ => self.find(n).map(|at| &self.stack[at].1.0),
                };
                x.is_some_and(|x| jit.hot.types.fits(x, ty, left))
            })
        })
    }
    fn new_loop(&self, through: Through, body: &Block, look: Look) -> Option<LoopForm> {
        let mut jit = self.jit.borrow_mut();
        let Jit { engine, hot, .. } = &mut *jit;
        let around = |n: &str| self.read(n);
        let root = Root::Loop(through, body, &around, self.depth > 0);
        let program = Program::new(root, &self.functions, &self.structs, &mut hot.types, look)?;
        let (code, room) = engine
            .get()?
            .program(&program, shared_by(&mut hot.shared)?)?;
        let vars = program.units[0].unit.vars.iter().filter(|v| v.outer);
        let around = vars.map(|v| (Word::from(&*v.name), v.ty.clone())).collect();
        #[cfg(test)]
        {
            hot.made[0] += 1
        }
        // SAFETY: the first unit is a loop, which has this signature.
        let code = unsafe { std::mem::transmute::<*const u8, LoopEntry>(code) };
        Some(LoopForm { around, code, room })
    }
    fn run_loop(&mut self, found: &Found, list: Option<Value>, range: Range<i64>) -> Fast {
        let (form, warm) = found;
        let is_list = |n: &Word| list.is_some() && **n == *SOURCE;
        let mut frame = Vec::with_capacity(form.around.len() + 1);
        for (n, _) in &form.around {
            frame.push(match &list {
                Some(x) if is_list(n) => x.clone(),
                _ => {
                    let at = self.find(n).expect("the variable was there");
                    std::mem::replace(&mut self.stack[at].1.0, Value::Unit)
                }
            })
        }
        frame.push(Value::Unit);
        let depth = self.depth as i64;
        let ctx = self.context();
        // SAFETY: the values have the types for which the code was made, and there is room
        // for the answer. The engine that owns the code lives in this Vm.
        let mut run = || unsafe { (form.code)(frame.as_mut_ptr(), range.start, range.end, depth) };
        let status = match warm {
            Some(warm) => warm.timed(run),
            None => run(),
        };
        let answer = frame.pop().unwrap_or(Value::Unit);
        for ((n, _), x) in form.around.iter().zip(frame) {
            if !is_list(n) {
                let at = self.find(n).expect("the variable was there");
                self.stack[at].1.0 = x
            }
        }
        const FINISHED: i64 = DONE as i64;
        const ANSWERED: i64 = ANSWER as i64;
        match status {
            FINISHED => Fast::Done,
            ANSWERED => Fast::Answer(answer),
            _ => Fast::Failed(failure(ctx)),
        }
    }
    /// Lets machine code find this Vm.
    fn context(&mut self) -> *mut Ctx {
        let vm = &raw mut *self;
        let mut jit = self.jit.borrow_mut();
        let shared = jit.hot.shared.as_mut().expect("code was made");
        shared.ctx.vm = vm;
        &raw mut *shared.ctx
    }
    /// Calls a function of the program.
    #[inline(always)]
    pub fn call_own<V>(&mut self, own: &Own, mut v: V) -> R<Value>
    where
        V: AsMut<[Value]> + IntoIterator<Item = Value>,
    {
        own.warm.enter();
        let answer = match own.warm.hot(1) {
            true => self.hot_call(own, v.as_mut()),
            false => None,
        };
        let answer = answer.unwrap_or_else(|| self.enter(&own.f, v));
        own.warm.leave();
        answer
    }
    /// None: the interpreter must run it, also to say what is wrong with the arguments.
    #[inline(never)]
    fn hot_call(&mut self, own: &Own, args: &mut [Value]) -> Option<R<Value>> {
        let f = &own.f;
        let wrong = |((_, t), x): (&(_, String), &Value)| x.check(t).is_err();
        if self.depth >= fast::DEEPEST || f.0.iter().zip(&*args).any(wrong) {
            return None;
        }
        let (form, much) = self.call_form(own, args)?;
        if !form.room.is_there(self) {
            return None;
        }
        let mut answer = MaybeUninit::uninit();
        let depth = self.depth as i64 + 1;
        let ctx = self.context();
        // SAFETY: the arguments have the types for which the code was made. The engine that
        // owns the code lives in this Vm.
        let mut run = || unsafe { (form.code)(args.as_mut_ptr(), answer.as_mut_ptr(), depth) };
        let status = match much {
            true => own.warm.timed(run),
            false => run(),
        };
        if status == 0 {
            let e = failure(ctx);
            return Some(Err(self.placed(e, |e| f.annotate(e))));
        }
        // SAFETY: the code has written the answer.
        let answer = unsafe { answer.assume_init() };
        if !form.good
            && let Err(e) = answer.check(&f.1)
        {
            return Some(Err(e));
        }
        Some(Ok(answer))
    }
    /// The code for these arguments, and whether it was much work to find out that it is good.
    fn call_form(&self, own: &Own, args: &[Value]) -> Option<(Rc<CallForm>, bool)> {
        let most = own.warm.most(0);
        let mut forms = own.warm.forms.borrow_mut();
        let mut jit = self.jit.borrow_mut();
        let known = first(&forms, most, |form, left| {
            let mut all = form.args.iter().zip(args);
            all.all(|((ty, said), x)| *said || jit.hot.types.fits(x, ty, left))
        });
        if known.is_some() {
            return known;
        }
        if forms.len() > MOST_FORMS {
            return None;
        }
        let look = Look {
            most,
            general: forms.len() == MOST_FORMS,
            lasting: false,
        };
        let form = self.new_call(&mut jit, own, args, look);
        let Some(form) = form.map(Rc::new) else {
            own.warm.limit.set(None);
            return None;
        };
        forms.push(form.clone());
        Some((form, true))
    }
    fn new_call(&self, jit: &mut Jit, own: &Own, args: &[Value], look: Look) -> Option<CallForm> {
        let Jit { engine, hot, .. } = jit;
        let structs = &self.structs;
        let mut left = look.most;
        let mut known = vec![];
        for ((_, t), x) in own.f.0.iter().zip(args) {
            let named = hot.types.named(t, structs);
            if named.exact() {
                known.push((named, true));
                continue;
            }
            let ty = hot.types.of(x, structs, &mut left);
            let ty = if look.general { ty.general() } else { ty };
            known.push((hot.types.narrow(ty, t, structs), false))
        }
        let types: Vec<_> = known.iter().map(|x| x.0.clone()).collect();
        let root = Root::Function(&own.name, &types);
        let program = Program::new(root, &self.functions, structs, &mut hot.types, look)?;
        let (code, room) = engine
            .get()?
            .program(&program, shared_by(&mut hot.shared)?)?;
        let result = &program.units[0].unit.result;
        #[cfg(test)]
        {
            hot.made[1] += 1
        }
        Some(CallForm {
            args: known,
            good: program.types.passes(result, &own.f.1) == Some(true),
            // SAFETY: the first unit is a function, whose entry has this signature.
            code: unsafe { std::mem::transmute::<*const u8, CallEntry>(code) },
            room,
        })
    }
}
fn shared_by(all: &mut Option<Shared>) -> Option<&mut Shared> {
    if all.is_none() {
        *all = Shared::new()
    }
    all.as_mut()
}
/// Why the code failed.
fn failure(ctx: *mut Ctx) -> String {
    // SAFETY: the context lives in the Vm that ran the code.
    let error = unsafe { (*ctx).error.take() };
    error.expect("code that fails says why")
}

#[cfg(test)]
pub mod tests;
