// Functions from numbers to a number, or to a Bool, as machine code when called often.
use super::*;
pub use stack::DEEPEST;
use std::cell::{Cell, RefCell};
/// The most bytes that a call of machine code for numbers may take.
pub const FRAME: usize = 4096;
const MOST_PARAMETERS: usize = 8;
// How often the plan is made again for arguments of other kinds.
const MOST_PLANS: u32 = 4;
// Calls before the first plan, which costs more than a short function.
const ENOUGH: u32 = 16;
// How many times slower than a plan the interpreter is.
const SLOWER: u64 = 4;
// Rounds taken for a loop inside, whose number is not known.
const ROUNDS: u64 = 32;

pub struct Pure {
    name: Rc<str>,
    calls: Cell<u32>,
    plan: RefCell<Option<Rc<ir::Plan>>>,
    plans: Cell<u32>,
    code: Cell<jit::Code<jit::CallCode>>,
}
impl Pure {
    /// None: the function has other values than numbers.
    pub fn new(n: &str, f: &Function) -> Option<Self> {
        let number = |ty: &str| ty.is_empty() || ir::Kind::of(ty).is_some();
        ((1..=MOST_PARAMETERS).contains(&f.0.len())
            && number(&f.1)
            && f.0.iter().all(|p| number(&p.1)))
        .then(|| Self {
            name: shared(n),
            calls: Cell::new(0),
            plan: RefCell::new(None),
            plans: Cell::new(0),
            code: Cell::new(jit::Code::Cold(0)),
        })
    }
}
impl Pure {
    /// Whether there can still be code for numbers.
    pub fn hopeful(&self) -> bool {
        !matches!(self.code.get(), jit::Code::Never)
    }
}

impl Vm {
    /// The answer of a function, when there is machine code for these arguments. None also
    /// when it fails, because the interpreter then says why.
    #[inline(never)]
    pub fn compiled(&mut self, pure: &Pure, f: &Function, args: &[Value]) -> Option<Value> {
        if let jit::Code::Never = pure.code.get() {
            return None;
        }
        if pure.calls.get() < ENOUGH && !self.jit.borrow().always() {
            pure.calls.set(pure.calls.get() + 1);
            return None;
        }
        let known = pure.plan.borrow().clone();
        let mut words = [0; MOST_PARAMETERS];
        let fits = |plan: &ir::Plan, words: &mut [i64]| {
            let kinds = plan.slots.iter().map(|s| s.kind);
            args.iter().zip(kinds).zip(words).all(|((x, kind), word)| {
                kind.word(x).is_some_and(|x| {
                    *word = x;
                    true
                })
            })
        };
        let plan = match known {
            Some(plan) if fits(&plan, &mut words) => plan,
            _ => {
                pure.plans.set(pure.plans.get() + 1);
                let kinds: Option<Vec<_>> = args.iter().map(ir::Kind::number).collect();
                let plan = kinds
                    .filter(|_| pure.plans.get() <= MOST_PLANS)
                    .and_then(|k| ir::Plan::function(&pure.name, f, &k, &self.functions));
                let Some(plan) = plan else {
                    pure.code.set(jit::Code::Never);
                    return None;
                };
                let plan = Rc::new(plan);
                *pure.plan.borrow_mut() = Some(plan.clone());
                pure.code.set(jit::Code::Cold(0));
                fits(&plan, &mut words).then_some(plan)?
            }
        };
        if let jit::Code::Cold(work) = pure.code.get() {
            let rounds = if plan.looped { ROUNDS } else { 1 };
            let work = work + plan.steps as u64 * SLOWER * rounds;
            pure.code.set(self.jit.borrow_mut().call_code(&plan, work))
        }
        let jit::Code::Ready(code) = pure.code.get() else {
            return None;
        };
        if !self.end.after(DEEPEST.saturating_sub(self.depth), FRAME) {
            return None;
        }
        let mut answer = 0;
        // SAFETY: the code was made for this plan, `words` holds an argument for each of its
        // parameters, `answer` outlives the call, and the engine that owns the code lives in
        // the same Vm.
        let status = unsafe { code(words.as_ptr(), self.depth as i64 + 1, &mut answer) };
        (status == 0).then(|| plan.answer.map(|kind| kind.value(answer)))?
    }
}
