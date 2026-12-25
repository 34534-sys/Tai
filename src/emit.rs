// Machine code from units with types.
//
// Numbers are in registers. Any other value is in a cell: 16 bytes with the kind of value
// and the number or address, as the interpreter has it. An expression mostly gives the
// address of a value that somebody else owns, and only what is stored gets an owner more.
//
// Which cells hold a value is known at every place of the code. When something fails, the
// code jumps to blocks that end exactly those values, so that nothing has to be written
// down for this while all goes well.
use super::*;
use crate::{
    code::{Act, Kind, Node, Program, Step, Ty, Types, Unit, Var, counted},
    ir::{Math, Op, Test},
    jit::{
        ANSWER, DONE, FAILED,
        engine::{Engine, checked, cos, exp, log, memory, power, remainder, round, sin},
    },
    support::{self, Ctx, Layout, Outside, fault, stored, tag},
};
use cranelift_codegen::{
    inline::{Inline, InlineCommand},
    ir::{
        AbiParam, Block, ExternalName, FuncRef, Function as Body, Inst, InstBuilder,
        InstructionData, MemFlagsData, Opcode, SigRef, Signature, StackSlot, StackSlotData,
        StackSlotKind, TrapCode, Type, Value as V,
        condcodes::{FloatCC, IntCC},
        types::{F64, I8, I32, I64},
    },
    isa::CallConv,
};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_jit::JITModule;
use cranelift_module::{FuncId, Linkage, Module};
use facts::{Facts, Limits};
use rows::Inside;
use std::{any::Any, borrow::Cow};

mod facts;
mod loose;
mod rows;
mod views;

/// Things whose address is part of the code.
#[derive(Default)]
pub struct Kept(Vec<Box<dyn Any>>);
impl Kept {
    fn keep<T: 'static>(&mut self, x: T) -> i64 {
        let x = Box::new(x);
        let at = std::ptr::from_ref(&*x).expose_provenance() as i64;
        self.0.push(x);
        at
    }
}
/// What the code of all units shares.
pub struct Shared {
    pub ctx: Box<Ctx>,
    pub layout: Layout,
    pub kept: Kept,
    /// Empty values, by their type.
    empty: Vec<(Ty, i64)>,
}
impl Shared {
    pub fn new() -> Option<Self> {
        Some(Self {
            ctx: Box::default(),
            layout: Layout::find()?,
            kept: Kept::default(),
            empty: vec![],
        })
    }
    /// The address of a block that code leaves in place of one that it takes. None: a value
    /// of this type may be a number, so Unit is enough.
    fn empty(&mut self, ty: &Ty, types: &Types) -> Option<i64> {
        // What would be in it makes no difference.
        let ty = ty.clone().general();
        if let Some((_, block)) = self.empty.iter().find(|(t, _)| *t == ty) {
            return Some(*block);
        }
        let x = match ty {
            Ty::Text => Value::String("".into()),
            Ty::List(_) => Value::Array(Rc::new(vec![].into())),
            Ty::Dict(_) => dict(Fields::new()),
            Ty::Struct(id) => Value::Struct(Struct::new(types.records[id].schema.shape, [])),
            _ => return None,
        };
        // SAFETY: values of these types are the address of a block at this place.
        let block = unsafe { std::ptr::from_ref(&x).cast::<i64>().add(1).read() };
        // It never ends, because one of its owners is here.
        self.kept.keep(x);
        self.empty.push((ty, block));
        Some(block)
    }
}

/// A place in memory for a value.
#[derive(Clone, Copy)]
enum Spot {
    /// By its number in the frame of the function.
    Cell(usize),
    At(V, i32),
}
/// What an expression gives.
enum Got {
    /// Unit, or nothing because this place is never reached.
    Nothing,
    Number(V),
    /// A value that something else owns until the end of the statement.
    Lent(Spot),
    /// A value of its own, in this cell.
    Own(usize),
    /// A value of its own where it was wanted.
    Placed,
}
/// Where a variable is.
#[derive(Clone, Copy)]
enum Home {
    Nothing,
    Number(Variable),
    Value(Spot),
    /// The address of a value that something else owns.
    Lent(Variable),
}
/// Where a value is that can be taken away if nobody else sees that.
struct Source {
    at: Spot,
    /// The blocks that it is in. None of them may have another owner.
    around: Vec<V>,
    /// Whether it is in one of them at all, and not a copy. None: always.
    real: Option<V>,
}
/// Something that must end when the code leaves, and what is under it.
struct Live {
    what: What,
    under: Option<usize>,
    /// Ends this and what is under it, and then fails.
    end: Option<Block>,
}
#[derive(Clone)]
enum What {
    /// The value in a cell.
    Value(usize, Ty),
    /// The last file that was opened.
    Rows,
    /// Nothing. An `attempt` goes on when something fails above this.
    Attempt,
}
struct Around {
    next: Block,
    end: Block,
    live: Option<usize>,
    /// Whether some round ends the loop.
    broken: bool,
}
pub struct Emit<'e, 'b, 'p> {
    b: FunctionBuilder<'b>,
    module: &'e mut JITModule,
    program: &'e Program<'p>,
    unit: &'e Unit,
    /// The functions of units.
    ids: &'e [Option<FuncId>],
    called: HashMap<usize, FuncRef>,
    shared: &'e mut Shared,
    call: CallConv,
    signatures: HashMap<(Vec<Type>, Option<Type>), SigRef>,
    slot: StackSlot,
    used: usize,
    most: usize,
    homes: Vec<Home>,
    uses: Vec<views::Uses>,
    views: Vec<Option<views::View>>,
    keeps: &'e views::Keeps,
    facts: Facts<'e>,
    live: Option<usize>,
    lives: Vec<Live>,
    loops: Vec<Around>,
    line: usize,
    /// Whether the program gets here.
    open: bool,
    /// Blocks that report an error, by the line, the error and the values to end.
    faults: Vec<(usize, i64, Option<usize>, Block)>,
    failed: Block,
    depth: V,
    /// The numbers given to a loop.
    given: [V; 2],
    /// The variables around a loop.
    frame: Option<V>,
    /// Where an answer goes that is no number.
    out: Option<V>,
    /// A cell whose value went there already.
    gone: Option<usize>,
}

/// The register for a value that is just a number.
fn register(ty: &Ty) -> Option<Type> {
    match ty {
        Ty::Int => Some(I64),
        Ty::Real => Some(F64),
        Ty::Bool => Some(I8),
        _ => None,
    }
}
fn kind(ty: &Ty) -> Option<i64> {
    Some(match ty {
        Ty::Int => tag::INT,
        Ty::Real => tag::REAL,
        Ty::Bool => tag::BOOL,
        Ty::Unit => tag::UNIT,
        Ty::Text => tag::TEXT,
        Ty::List(_) => tag::LIST,
        Ty::Dict(_) => tag::DICT,
        Ty::Struct(_) => tag::STRUCT,
        Ty::Any | Ty::Never => return None,
    })
}
/// How an array with elements of this type most likely stores them.
fn storage(elem: &Ty) -> i64 {
    match elem {
        Ty::Int => stored::INT,
        Ty::Real => stored::REAL,
        Ty::Bool => stored::BOOL,
        _ => stored::MIXED,
    }
}
/// Where the first free block for structs of this shape is, if this thread has such blocks.
fn free_blocks(shape: &Shape) -> Option<i64> {
    let steps = Struct::layout(shape.fields.len())
        .size()
        .div_ceil(pool::STEP);
    let lists = pool::lists().filter(|_| steps <= pool::MOST)?;
    Some((lists + steps * size_of::<usize>()) as i64)
}
const FLAGS: MemFlagsData = MemFlagsData::trusted();
const CELL: usize = size_of::<Value>();

impl Engine {
    /// The code of the first unit, together with all units it needs. A loop is a `LoopEntry`
    /// and a function a `CallEntry`.
    pub fn program(&mut self, program: &Program, shared: &mut Shared) -> Option<*const u8> {
        let _writing = memory::Writing::start();
        let units: Vec<_> = program.units.iter().map(|u| &u.unit).collect();
        let mut needed = vec![false; units.len()];
        let mut open = vec![0];
        while let Some(u) = open.pop() {
            if !std::mem::replace(&mut needed[u], true) {
                called(&units[u].body, &mut open)
            }
        }
        let is_loop = units[0].name.is_empty();
        let mut ids = vec![None; units.len()];
        for (u, unit) in units.iter().enumerate().filter(|(u, _)| needed[*u]) {
            let sig = if is_loop && u == 0 {
                self.outer_signature(4)?
            } else {
                signature(unit)
            };
            self.count += 1;
            let name = format!("tai{}", self.count);
            let module = self.module.as_mut()?;
            ids[u] = Some(module.declare_function(&name, Linkage::Local, &sig).ok()?)
        }
        let keeps = views::keeps(&units);
        let mut bodies = vec![None; units.len()];
        for (u, unit) in units.iter().enumerate().filter(|(u, _)| needed[*u]) {
            let is_loop = is_loop && u == 0;
            let sig = if is_loop {
                self.outer_signature(4)?
            } else {
                signature(unit)
            };
            self.unit(program, unit, sig, (&ids, &keeps), shared, is_loop)?;
            bodies[u] = Some(self.body())
        }
        let known = ids.iter().zip(0..);
        let known: Known = known
            .filter_map(|(id, u)| Some(((*id)?.as_u32(), u)))
            .collect();
        self.put_in(&units, &known, &mut bodies)?;
        // Many are not called any more.
        let mut open = vec![0];
        while let Some(u) = open.pop() {
            if let Some(body) = bodies[u].take() {
                open.extend(still_called(&body, &known));
                self.context.func = body;
                self.fill(ids[u]?)?
            }
        }
        let entry = if is_loop {
            ids[0]?
        } else {
            self.entry(units[0], ids[0]?)?
        };
        self.finish(entry)
    }
    /// Some words in, and one word out.
    fn outer_signature(&self, count: usize) -> Option<Signature> {
        let mut sig = self.module.as_ref()?.make_signature();
        sig.params = vec![AbiParam::new(I64); count];
        sig.returns = vec![AbiParam::new(I64)];
        Some(sig)
    }
    fn unit(
        &mut self,
        program: &Program,
        unit: &Unit,
        sig: Signature,
        (ids, keeps): (&[Option<FuncId>], &views::Keeps),
        shared: &mut Shared,
        is_loop: bool,
    ) -> Option<()> {
        if self.full {
            return None;
        }
        let module = self.module.as_mut()?;
        let call = module.target_config().default_call_conv;
        self.context.func.signature = sig;
        let mut b = FunctionBuilder::new(&mut self.context.func, &mut self.builder);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let failed = b.create_block();
        b.set_cold_block(failed);
        let slot = b.create_sized_stack_slot(StackSlotData::new(
            StackSlotKind::ExplicitSlot,
            CELL as u32,
            4,
        ));
        let params = b.block_params(entry).to_vec();
        let zero = b.ins().iconst(I64, 0);
        let mut e = Emit {
            b,
            module,
            program,
            unit,
            ids,
            called: HashMap::new(),
            shared,
            call,
            signatures: HashMap::new(),
            slot,
            used: 0,
            most: 0,
            homes: vec![Home::Nothing; unit.vars.len()],
            uses: views::uses(unit, keeps),
            views: vec![None; unit.vars.len()],
            keeps,
            facts: Facts::new(unit.vars.len()),
            live: None,
            lives: vec![],
            loops: vec![],
            line: 0,
            open: true,
            faults: vec![],
            failed,
            depth: zero,
            given: [zero; 2],
            frame: None,
            out: None,
            gone: None,
        };
        if is_loop {
            e.whole_loop(&params)
        } else {
            e.whole_function(&params)
        }
        e.endings();
        let (most, mut b) = (e.most, e.b);
        b.func.sized_stack_slots[slot].size = (most * CELL) as u32;
        b.seal_all_blocks();
        let config = module.target_config();
        b.finalize(config);
        Some(())
    }
    /// What was written last.
    fn body(&mut self) -> Body {
        std::mem::replace(&mut self.context.func, Body::new())
    }
    /// Puts short functions in place of their calls.
    fn put_in(
        &mut self,
        units: &[&Unit],
        known: &Known,
        bodies: &mut [Option<Body>],
    ) -> Option<()> {
        // The ones that are called come first, so what is put in has no more to put in itself.
        let mut order = vec![];
        let mut seen = vec![false; units.len()];
        let mut open = vec![(0, false)];
        while let Some((u, done)) = open.pop() {
            if done {
                order.push(u)
            } else if !std::mem::replace(&mut seen[u], true) {
                open.push((u, true));
                let mut next = vec![];
                called(&units[u].body, &mut next);
                open.extend(next.into_iter().map(|u| (u, false)))
            }
        }
        for u in order {
            let body = bodies[u].take()?;
            // One or two calls to itself are put in once, as in the plans for numbers.
            if Short::fits(&body)
                && let own = still_called(&body, known).into_iter().filter(|v| *v == u)
                && matches!(own.count(), 1 | 2)
            {
                bodies[u] = Some(body.clone())
            }
            self.context.func = body;
            let most = self.context.func.dfg.num_insts() + Short::MORE;
            let short = Short {
                known,
                bodies,
                most,
            };
            if self.context.inline(short).is_err() {
                self.context.clear();
                return None;
            }
            bodies[u] = Some(self.body())
        }
        Some(())
    }
    /// Lets the interpreter call a function.
    fn entry(&mut self, unit: &Unit, inner: FuncId) -> Option<FuncId> {
        let sig = self.outer_signature(3)?;
        let types: Vec<_> = unit.args.clone();
        let result = unit.result.clone();
        self.define(sig, |body, module, _| {
            let inner = module.declare_func_in_func(inner, body.b.func);
            let [from, out, depth] = body.params();
            let mut args = vec![];
            for (i, t) in types.iter().enumerate() {
                let at = (i * CELL) as i32;
                match register(t) {
                    Some(r) => args.push(body.b.ins().load(r, FLAGS, from, at + 8)),
                    None if *t == Ty::Unit => {}
                    None => args.push(body.b.ins().iadd_imm_s(from, i64::from(at))),
                }
            }
            if counted(&result) {
                args.push(out)
            }
            args.push(depth);
            let call = body.b.ins().call(inner, &args);
            let results = body.b.inst_results(call).to_vec();
            if let Some(kind) = kind(&result)
                && !counted(&result)
            {
                let kind = body.int(kind);
                body.b.ins().store(FLAGS, kind, out, 0);
                if let Some(&x) = results.get(1) {
                    body.b.ins().store(FLAGS, x, out, 8);
                }
            }
            let ok = body.b.ins().uextend(I64, results[0]);
            body.b.ins().return_(&[ok]);
            body.b.switch_to_block(body.failed);
            let zero = body.int(0);
            body.b.ins().return_(&[zero]);
        })
    }
}
/// The units of functions, by their numbers.
type Known = HashMap<u32, usize>;
/// Finds the short functions among those that are called.
struct Short<'s> {
    known: &'s Known,
    bodies: &'s [Option<Body>],
    /// How many instructions the function around may have before the last one is put in.
    most: usize,
}
impl Short<'_> {
    /// The instructions of a short function. Longer ones gain little.
    const LENGTH: usize = 60;
    /// By how many instructions a function may grow. Each takes about a microsecond.
    const MORE: usize = 1000;
    fn fits(body: &Body) -> bool {
        body.dfg.num_insts() <= Self::LENGTH
    }
}
impl Inline for Short<'_> {
    fn inline(
        &mut self,
        around: &Body,
        _: Inst,
        _: Opcode,
        f: FuncRef,
        _: &[V],
    ) -> InlineCommand<'_> {
        let body = unit_of(around, f, self.known).and_then(|u| self.bodies[u].as_ref());
        match body.filter(|b| Self::fits(b) && around.dfg.num_insts() < self.most) {
            Some(body) => InlineCommand::Inline {
                callee: Cow::Borrowed(body),
                visit_callee: false,
            },
            None => InlineCommand::KeepCall,
        }
    }
}
/// Which unit a function is.
fn unit_of(around: &Body, f: FuncRef, known: &Known) -> Option<usize> {
    match &around.dfg.ext_funcs[f].name {
        ExternalName::User(name) => {
            let name = &around.params.user_named_funcs()[*name];
            known.get(&name.index).copied()
        }
        _ => None,
    }
}
/// The units that a function calls.
fn still_called(body: &Body, known: &Known) -> Vec<usize> {
    let all = body
        .layout
        .blocks()
        .flat_map(|b| body.layout.block_insts(b));
    let calls = all.filter_map(|i| match body.dfg.insts[i] {
        InstructionData::Call { func_ref, .. } => unit_of(body, func_ref, known),
        _ => None,
    });
    calls.collect()
}
/// Numbers in registers, addresses of other values, the place for an answer that is no
/// number, and the depth. Gives whether it worked, and the answer if it is a number.
fn signature(unit: &Unit) -> Signature {
    let mut sig = Signature::new(CallConv::Tail);
    for t in unit.args.iter().filter(|t| **t != Ty::Unit) {
        sig.params.push(AbiParam::new(register(t).unwrap_or(I64)))
    }
    if counted(&unit.result) {
        sig.params.push(AbiParam::new(I64))
    }
    sig.params.push(AbiParam::new(I64));
    sig.returns.push(AbiParam::new(I32));
    if let Some(r) = register(&unit.result) {
        sig.returns.push(AbiParam::new(r))
    }
    sig
}
/// All units that are called there.
fn called(steps: &[Step], found: &mut Vec<usize>) {
    fn inside(x: &Node, found: &mut Vec<usize>) {
        if let Kind::Call(u, ..) = x.kind {
            found.push(u)
        }
        for x in x.children() {
            inside(x, found)
        }
    }
    for (_, act) in steps {
        for x in act.nodes() {
            inside(x, found)
        }
        for b in act.blocks() {
            called(b, found)
        }
    }
}

// Memory and small steps.
impl<'e> Emit<'e, '_, '_> {
    fn int(&mut self, x: i64) -> V {
        self.b.ins().iconst(I64, x)
    }
    /// A block for what comes next. It is far away from the code that runs often if this one is.
    fn block(&mut self) -> Block {
        let new = self.b.create_block();
        let here = self.b.current_block();
        if here.is_some_and(|b| self.b.func.layout.is_cold(b)) {
            self.b.set_cold_block(new)
        }
        new
    }
    fn cold(&mut self) -> Block {
        let new = self.b.create_block();
        self.b.set_cold_block(new);
        new
    }
    fn go(&mut self, to: Block) {
        self.b.ins().jump(to, &[]);
    }
    fn enter(&mut self, b: Block) {
        self.b.switch_to_block(b)
    }
    fn load(&mut self, ty: Type, from: Spot, at: i32) -> V {
        match from {
            Spot::Cell(i) => {
                let at = (i * CELL) as i32 + at;
                let p = self.b.ins().stack_addr(I64, self.slot, at);
                self.b.ins().load(ty, FLAGS, p, 0)
            }
            Spot::At(p, more) => self.b.ins().load(ty, FLAGS, p, more + at),
        }
    }
    fn store(&mut self, x: V, to: Spot, at: i32) {
        match to {
            Spot::Cell(i) => {
                let at = (i * CELL) as i32 + at;
                let p = self.b.ins().stack_addr(I64, self.slot, at);
                self.b.ins().store(FLAGS, x, p, 0);
            }
            Spot::At(p, more) => {
                self.b.ins().store(FLAGS, x, p, more + at);
            }
        }
    }
    fn address(&mut self, s: Spot) -> V {
        match s {
            Spot::Cell(i) => {
                let at = (i * CELL) as i32;
                self.b.ins().stack_addr(I64, self.slot, at)
            }
            Spot::At(p, 0) => p,
            Spot::At(p, at) => self.b.ins().iadd_imm_s(p, i64::from(at)),
        }
    }
    /// Cells beside each other for the rest of the statement.
    fn cells(&mut self, count: usize) -> usize {
        let first = self.used;
        self.used += count;
        self.most = self.most.max(self.used);
        first
    }
    fn cell(&mut self) -> usize {
        self.cells(1)
    }
    /// The cell now has a value that must end.
    fn own(&mut self, cell: usize, ty: &Ty) {
        self.keep(What::Value(cell, ty.clone()), None)
    }
    fn keep(&mut self, what: What, end: Option<Block>) {
        self.lives.push(Live {
            what,
            under: self.live,
            end,
        });
        self.live = Some(self.lives.len() - 1)
    }
    /// Somebody else has the value of the cell now.
    fn disown(&mut self, cell: usize) {
        let mut above: Vec<usize> = vec![];
        let mut at = self.live;
        while let Some(i) = at {
            let Live {
                ref what, under, ..
            } = self.lives[i];
            if matches!(what, What::Value(c, _) if *c == cell) {
                self.live = under;
                for i in above.into_iter().rev() {
                    self.keep(self.lives[i].what.clone(), None)
                }
                return;
            }
            above.push(i);
            at = under
        }
        unreachable!("the cell has no value")
    }
    /// The block that ends these values and then fails.
    fn end(&mut self, live: Option<usize>) -> Block {
        let Some(i) = live else { return self.failed };
        if let Some(b) = self.lives[i].end {
            return b;
        }
        let new = self.cold();
        self.lives[i].end = Some(new);
        new
    }
    /// Writes the blocks for errors, which are only known in the end.
    fn endings(&mut self) {
        for (line, what, live, b) in std::mem::take(&mut self.faults) {
            self.enter(b);
            let args = [line as i64, what].map(|x| self.int(x));
            let ctx = self.ctx();
            self.outside(support::fault as *const (), &[ctx, args[0], args[1]], None);
            let end = self.end(live);
            self.go(end)
        }
        // Ending one value may need the block for the one before it.
        for i in (0..self.lives.len()).rev() {
            let Live {
                ref what,
                under,
                end,
            } = self.lives[i];
            let Some(b) = end else { continue };
            match *what {
                What::Value(cell, _) => {
                    self.enter(b);
                    let p = self.address(Spot::Cell(cell));
                    self.outside(support::release as *const (), &[p], None);
                }
                What::Rows => {
                    self.enter(b);
                    self.close_rows()
                }
                // This block is there already.
                What::Attempt => continue,
            }
            let next = self.end(under);
            self.go(next)
        }
    }
    fn ctx(&mut self) -> V {
        let at = std::ptr::from_ref(&*self.shared.ctx).expose_provenance();
        self.int(at as i64)
    }
    /// Calls a function outside, whose numbers and addresses are all words or Floats.
    fn outside(&mut self, f: *const (), args: &[V], gives: Option<Type>) -> Option<V> {
        let types: Vec<_> = args
            .iter()
            .map(|&x| self.b.func.dfg.value_type(x))
            .collect();
        let key = (types, gives);
        let sig = match self.signatures.get(&key) {
            Some(sig) => *sig,
            None => {
                let mut sig = Signature::new(self.call);
                sig.params = key.0.iter().map(|&t| AbiParam::new(t)).collect();
                sig.returns = gives.into_iter().map(AbiParam::new).collect();
                let sig = self.b.import_signature(sig);
                self.signatures.insert(key, sig);
                sig
            }
        };
        let f = self.int(f.expose_provenance() as i64);
        let call = self.b.ins().call_indirect(sig, f, args);
        self.b.inst_results(call).first().copied()
    }
    /// Calls a function that gives a word.
    fn ask(&mut self, f: *const (), args: &[V]) -> V {
        self.outside(f, args, Some(I64)).expect("it gives a word")
    }
    /// Goes on only if this is not zero. Whoever made it zero has said why.
    fn must(&mut self, ok: V) {
        let (next, end) = (self.block(), self.end(self.live));
        self.b.ins().brif(ok, next, &[], end, &[]);
        self.enter(next)
    }
    fn fault_if(&mut self, bad: V, what: i64) {
        let known = self
            .faults
            .iter()
            .find(|f| (f.0, f.1, f.2) == (self.line, what, self.live));
        let to = match known {
            Some(f) => f.3,
            None => {
                let new = self.cold();
                self.faults.push((self.line, what, self.live, new));
                new
            }
        };
        let next = self.block();
        self.b.ins().brif(bad, to, &[], next, &[]);
        self.enter(next)
    }
    /// Nothing after this runs. What is still written goes nowhere.
    fn dead(&mut self) {
        let code = TrapCode::unwrap_user(1);
        self.b.ins().trap(code);
        self.closed()
    }
    /// After a jump away.
    fn closed(&mut self) {
        self.open = false;
        let nowhere = self.block();
        self.enter(nowhere)
    }
    /// Goes to a block if the program gets here at all.
    fn leave(&mut self, to: Block) -> bool {
        if self.open {
            self.go(to)
        } else {
            self.b.ins().trap(TrapCode::unwrap_user(1));
        }
        self.open
    }

    // Values.
    fn tag(&mut self, s: Spot) -> V {
        match s {
            Spot::Cell(_) => {
                let p = self.address(s);
                self.b.ins().uload8(I64, FLAGS, p, 0)
            }
            Spot::At(p, at) => self.b.ins().uload8(I64, FLAGS, p, at),
        }
    }
    fn word(&mut self, s: Spot) -> V {
        self.load(I64, s, 8)
    }
    /// Both words of a value.
    fn words(&mut self, s: Spot, ty: &Ty) -> [V; 2] {
        let first = match kind(ty) {
            Some(kind) => self.int(kind),
            None => self.load(I64, s, 0),
        };
        [first, self.word(s)]
    }
    fn write(&mut self, [a, b]: [V; 2], to: Spot) {
        self.store(a, to, 0);
        self.store(b, to, 8)
    }
    /// A number, or Unit, as a value.
    fn write_number(&mut self, x: Option<V>, ty: &Ty, to: Spot) {
        let kind = self.int(kind(ty).unwrap_or(tag::UNIT));
        self.store(kind, to, 0);
        if let Some(x) = x {
            self.store(x, to, 8)
        }
    }
    /// One owner more for a value, given its two words.
    fn share(&mut self, [first, p]: [V; 2], ty: &Ty) {
        if !counted(ty) {
            return;
        }
        let done = self.if_counted(first, ty);
        let n = self.b.ins().load(I64, FLAGS, p, 0);
        let n = self.b.ins().iadd_imm_s(n, 1);
        self.b.ins().store(FLAGS, n, p, 0);
        if let Some(done) = done {
            self.go(done);
            self.enter(done)
        }
    }
    /// Goes on with values that have owners, and past the block with others.
    fn if_counted(&mut self, first: V, ty: &Ty) -> Option<Block> {
        if *ty != Ty::Any {
            return None;
        }
        // The other bytes of the word mean nothing.
        let kind = self.b.ins().band_imm_u(first, 0xff);
        let has = self
            .b
            .ins()
            .icmp_imm_u(IntCC::UnsignedGreaterThanOrEqual, kind, tag::TEXT);
        let (yes, done) = (self.block(), self.block());
        self.b.ins().brif(has, yes, &[], done, &[]);
        self.enter(yes);
        Some(done)
    }
    /// One owner less for a value.
    fn drop_value(&mut self, s: Spot, ty: &Ty) {
        if !counted(ty) {
            return;
        }
        let done = if *ty == Ty::Any {
            let first = self.tag(s);
            self.if_counted(first, ty)
        } else {
            None
        };
        let done = done.unwrap_or_else(|| self.block());
        let p = self.word(s);
        let n = self.b.ins().load(I64, FLAGS, p, 0);
        let last = self.b.ins().icmp_imm_u(IntCC::Equal, n, 1);
        let (free, less) = (self.block(), self.block());
        self.b.ins().brif(last, free, &[], less, &[]);
        self.enter(less);
        let n = self.b.ins().iadd_imm_s(n, -1);
        self.b.ins().store(FLAGS, n, p, 0);
        self.go(done);
        self.enter(free);
        match self.plain_block(ty) {
            Some(list) => {
                let next = self.b.ins().load(I64, FLAGS, list, 0);
                self.b.ins().store(FLAGS, next, p, 0);
                self.b.ins().store(FLAGS, p, list, 0);
            }
            None => {
                let p = self.address(s);
                self.outside(support::release as *const (), &[p], None);
            }
        }
        self.go(done);
        self.enter(done)
    }
    /// The list for the free block of a struct in which nothing has an owner. None: somebody
    /// else must free it.
    fn plain_block(&mut self, ty: &Ty) -> Option<V> {
        let Ty::Struct(id) = ty else { return None };
        let record = &self.program.types.records[*id];
        if record.fields.iter().any(counted) {
            return None;
        }
        let list = free_blocks(record.schema.shape)?;
        Some(self.int(list))
    }
    /// The block of a new struct, without its values.
    fn new_block(&mut self, shape: &'static Shape) -> V {
        let at = std::ptr::from_ref(shape).expose_provenance();
        let shape_at = self.int(at as i64);
        let Some(list) = free_blocks(shape) else {
            return self.ask(support::block as *const (), &[shape_at]);
        };
        let list = self.int(list);
        let first = self.b.ins().load(I64, FLAGS, list, 0);
        let (fast, slow, done) = (self.block(), self.cold(), self.block());
        let new = self.b.append_block_param(done, I64);
        self.b.ins().brif(first, fast, &[], slow, &[]);
        self.enter(fast);
        let next = self.b.ins().load(I64, FLAGS, first, 0);
        self.b.ins().store(FLAGS, next, list, 0);
        let one = self.int(1);
        self.b.ins().store(FLAGS, one, first, 0);
        let at = support::SHAPE as i32;
        self.b.ins().store(FLAGS, shape_at, first, at);
        self.b.ins().jump(done, &[first.into()]);
        self.enter(slow);
        let other = self.ask(support::block as *const (), &[shape_at]);
        self.b.ins().jump(done, &[other.into()]);
        self.enter(done);
        new
    }
    /// Ends the values above `until`. They stay on the list, because this may be one of
    /// several ways out.
    fn drop_to(&mut self, until: Option<usize>) {
        let mut at = self.live;
        while at != until {
            let Some(i) = at else { break };
            let Live { what, under, .. } = &self.lives[i];
            at = *under;
            match what.clone() {
                What::Value(cell, _) if self.gone == Some(cell) => {}
                What::Value(cell, ty) => self.drop_value(Spot::Cell(cell), &ty),
                What::Rows => self.close_rows(),
                What::Attempt => unreachable!("no statement ends in an attempt"),
            }
        }
    }
    /// The end of a statement or a block.
    fn clear(&mut self, (live, used): (Option<usize>, usize)) {
        if self.open {
            self.drop_to(live)
        }
        self.live = live;
        self.used = used
    }
    fn mark(&self) -> (Option<usize>, usize) {
        (self.live, self.used)
    }
}

// Expressions.
impl<'e> Emit<'e, '_, '_> {
    /// Where the result of a function outside goes, and the cell if it is a new one.
    fn result(&mut self, to: Option<Spot>) -> (Spot, Option<usize>) {
        match to {
            Some(s) => (s, None),
            None => {
                let c = self.cell();
                (Spot::Cell(c), Some(c))
            }
        }
    }
    /// The result is there now.
    fn got(&mut self, (s, cell): (Spot, Option<usize>), ty: &Ty) -> Got {
        if *ty == Ty::Never {
            self.dead();
            return Got::Nothing;
        }
        if let Some(r) = register(ty) {
            return Got::Number(self.load(r, s, 8));
        }
        if *ty == Ty::Unit {
            return Got::Nothing;
        }
        match cell {
            Some(c) => {
                self.own(c, ty);
                Got::Own(c)
            }
            None => Got::Placed,
        }
    }
    /// A value that is lent, as what the type says.
    fn lent(&mut self, s: Spot, ty: &Ty) -> Got {
        match register(ty) {
            Some(r) => Got::Number(self.load(r, s, 8)),
            None if *ty == Ty::Unit => Got::Nothing,
            None => Got::Lent(s),
        }
    }
    fn zero(&mut self, ty: &Ty) -> V {
        match register(ty) {
            Some(F64) => self.b.ins().f64const(0.),
            Some(r) => self.b.ins().iconst(r, 0),
            None => self.int(0),
        }
    }
    fn number(&mut self, x: &'e Node) -> V {
        match self.eval(x, None) {
            Got::Number(v) => v,
            _ => {
                debug_assert!(!self.open, "{x:?} is a number");
                self.zero(&x.ty)
            }
        }
    }
    /// The place of a value that stays there until the end of the statement.
    fn value(&mut self, x: &'e Node) -> Spot {
        let got = self.eval(x, None);
        self.settle(got, &x.ty)
    }
    /// The same for a value that gets no other owner there.
    fn seen(&mut self, x: &'e Node) -> Spot {
        match x.kind {
            Kind::Var(v) if counted(&x.ty) => self.array(v),
            Kind::Element(_) | Kind::Field(..) if counted(&x.ty) => {
                let got = self.look_at(x);
                self.settle(got, &x.ty)
            }
            _ => self.value(x),
        }
    }
    /// An element of an array, or a field of a struct, for somebody who does not keep it.
    fn look_at(&mut self, x: &'e Node) -> Got {
        match &x.kind {
            Kind::Element(p) => {
                if let Some(got) = self.element_inside(p, &x.ty) {
                    return got;
                }
                let list = self.seen(&p[0]);
                let i = self.number(&p[1]);
                if let Kind::Var(v) = p[0].kind
                    && let Some((got, _)) = self.element_seen(v, i, &x.ty)
                {
                    return got;
                }
                self.element(list, i, &x.ty)
            }
            Kind::Field(a, i) => {
                let Ty::Struct(id) = a.ty else {
                    unreachable!("only structs have fields")
                };
                let s = self.seen(a);
                let at = self.field_of(s, id, *i);
                self.lent(at, &x.ty)
            }
            _ => unreachable!("{x:?} is no part"),
        }
    }
    fn settle(&mut self, got: Got, ty: &Ty) -> Spot {
        let number = match got {
            Got::Lent(s) => return s,
            Got::Own(c) => return Spot::Cell(c),
            Got::Number(v) => Some(v),
            Got::Nothing | Got::Placed => None,
        };
        let c = Spot::Cell(self.cell());
        self.write_number(number, ty, c);
        c
    }
    /// Puts a value of its own there. The place must have none.
    fn into(&mut self, x: &'e Node, to: Spot) {
        if let Kind::Take(place) = &x.kind {
            let from = self.source(place);
            let words = self.take(&from, &x.ty);
            return self.write(words, to);
        }
        match self.eval(x, Some(to)) {
            Got::Number(v) => self.write_number(Some(v), &x.ty, to),
            Got::Nothing => self.write_number(None, &Ty::Unit, to),
            Got::Lent(s) => {
                let words = self.words(s, &x.ty);
                self.share(words, &x.ty);
                self.write(words, to)
            }
            Got::Own(c) => {
                let words = self.words(Spot::Cell(c), &x.ty);
                self.disown(c);
                self.write(words, to)
            }
            Got::Placed => {}
        }
    }
    /// The words of a value of its own, which nobody ends if the program fails now.
    fn taken(&mut self, x: &'e Node) -> [V; 2] {
        if let Kind::Take(place) = &x.kind {
            let from = self.source(place);
            return self.take(&from, &x.ty);
        }
        match self.eval(x, None) {
            Got::Number(v) => {
                let kind = self.int(kind(&x.ty).unwrap_or(tag::UNIT));
                let v = match register(&x.ty) {
                    Some(F64) => self.b.ins().bitcast(I64, MemFlagsData::new(), v),
                    Some(I8) => self.b.ins().uextend(I64, v),
                    _ => v,
                };
                [kind, v]
            }
            Got::Lent(s) => {
                let words = self.words(s, &x.ty);
                self.share(words, &x.ty);
                words
            }
            Got::Own(c) => {
                self.disown(c);
                self.words(Spot::Cell(c), &x.ty)
            }
            Got::Nothing | Got::Placed => [self.int(tag::UNIT), self.int(0)],
        }
    }
    /// Values beside each other, each of its own. Gives the first cell.
    fn row(&mut self, all: impl ExactSizeIterator<Item = &'e Node>) -> usize {
        let first = self.cells(all.len());
        for (i, x) in all.enumerate() {
            self.into(x, Spot::Cell(first + i));
            if counted(&x.ty) {
                self.own(first + i, &x.ty)
            }
        }
        first
    }
    /// The values of a row now belong to somebody else.
    fn give<'x>(&mut self, first: usize, all: impl Iterator<Item = &'x Node>) {
        for (i, x) in all.enumerate() {
            if counted(&x.ty) {
                self.disown(first + i)
            }
        }
    }
    /// The address of values beside each other that are only looked at.
    fn look(&mut self, all: &'e [Node]) -> V {
        if let [x] = all {
            let s = self.value(x);
            return self.address(s);
        }
        let first = self.cells(all.len());
        let mut lent = vec![];
        for (i, x) in all.iter().enumerate() {
            let to = Spot::Cell(first + i);
            match self.eval(x, None) {
                Got::Number(v) => self.write_number(Some(v), &x.ty, to),
                Got::Lent(s) => lent.push((s, to, &x.ty)),
                Got::Own(c) => lent.push((Spot::Cell(c), to, &x.ty)),
                Got::Nothing | Got::Placed => self.write_number(None, &Ty::Unit, to),
            }
        }
        for (s, to, ty) in lent {
            let words = self.words(s, ty);
            self.write(words, to)
        }
        self.address(Spot::Cell(first))
    }
    fn eval(&mut self, x: &'e Node, to: Option<Spot>) -> Got {
        if let Some(v) = self.known(x) {
            return Got::Number(v);
        }
        let got = self.open_eval(x, to);
        if x.ty == Ty::Never && self.open {
            self.dead()
        }
        if let Got::Number(v) = got {
            self.note(x, v)
        }
        got
    }
    fn open_eval(&mut self, x: &'e Node, to: Option<Spot>) -> Got {
        match &x.kind {
            Kind::Const(v) => match v {
                Value::Int(i) => Got::Number(self.int(*i)),
                Value::F64(f) => Got::Number(self.b.ins().f64const(*f)),
                Value::Bool(b) => Got::Number(self.b.ins().iconst(I8, i64::from(*b))),
                v => {
                    let at = self.shared.kept.keep(v.clone());
                    Got::Lent(Spot::At(self.int(at), 0))
                }
            },
            Kind::Var(v) => {
                self.lend(*v);
                self.lend_rows(*v);
                match self.homes[*v] {
                    Home::Nothing => Got::Nothing,
                    Home::Number(r) => Got::Number(self.b.use_var(r)),
                    Home::Value(_) | Home::Lent(_) => Got::Lent(self.array(*v)),
                }
            }
            Kind::Given(i) => Got::Number(self.given[*i]),
            Kind::Calc(op, p) => {
                let (a, b) = (self.number(&p[0]), self.number(&p[1]));
                Got::Number(match x.ty {
                    Ty::Real => self.real(*op, a, b),
                    _ => {
                        let limits = [&p[0], &p[1]].map(|x| self.facts.limits(x));
                        self.integer(*op, [a, b], limits)
                    }
                })
            }
            Kind::Float(x) => {
                let x = self.number(x);
                Got::Number(self.b.ins().fcvt_from_sint(F64, x))
            }
            Kind::Compare(test, p) => {
                let (a, b) = (self.number(&p[0]), self.number(&p[1]));
                Got::Number(self.compare(&p[0].ty, *test, a, b))
            }
            Kind::Same(equal, p) => {
                let [mut a, mut b] = [self.value(&p[0]), self.value(&p[1])];
                if loose::text(&p[0]).is_some() {
                    std::mem::swap(&mut a, &mut b)
                }
                let known = p.iter().find_map(loose::text);
                let same = self.same_text(a, b, known);
                Got::Number(self.if_not(same, !equal))
            }
            Kind::And(_) | Kind::Or(_) => {
                let (yes, no, done) = (self.block(), self.block(), self.block());
                let [first, second] = self.branch(x, yes, no);
                self.facts = first.join(&second);
                let answer = self.b.append_block_param(done, I8);
                for (b, x) in [(yes, 1), (no, 0)] {
                    self.enter(b);
                    let x = self.b.ins().iconst(I8, x);
                    self.b.ins().jump(done, &[x.into()]);
                }
                self.enter(done);
                Got::Number(answer)
            }
            Kind::Not(x) => {
                let x = self.number(x);
                Got::Number(self.b.ins().bxor_imm_u(x, 1))
            }
            Kind::Join(parts) => {
                if let [n] = parts.as_slice()
                    && n.ty == Ty::Int
                {
                    let n = self.number(n);
                    let place = self.result(to);
                    let out = self.address(place.0);
                    self.outside(support::digits as *const (), &[n, out], None);
                    return self.got(place, &x.ty);
                }
                let from = self.look(parts);
                let count = self.int(parts.len() as i64);
                let place = self.result(to);
                let out = self.address(place.0);
                self.outside(support::join as *const (), &[from, count, out], None);
                self.got(place, &x.ty)
            }
            Kind::Length(a) => Got::Number(self.length(a)),
            Kind::Element(p) => {
                if counted(&x.ty) {
                    self.lend_element(p)
                }
                self.look_at(x)
            }
            Kind::Field(..) => self.look_at(x),
            Kind::Letter(p) => {
                let text = self.value(&p[0]);
                let i = self.number(&p[1]);
                let place = self.result(to);
                let line = self.int(self.line as i64);
                let args = [
                    self.ctx(),
                    self.address(text),
                    i,
                    self.address(place.0),
                    line,
                ];
                let ok = self.ask(support::letter as *const (), &args);
                self.must(ok);
                self.got(place, &x.ty)
            }
            Kind::Has(p) => Got::Number(self.any_has(p)),
            Kind::Lookup(p, as_field) => {
                let dict = self.value(&p[0]);
                let at = self.lookup(dict, &p[1], *as_field);
                self.lent(at, &x.ty)
            }
            Kind::Make(id, args, checks) => {
                let p = self.make(*id, args, checks);
                let place = self.result(to);
                let kind = self.int(tag::STRUCT);
                self.write([kind, p], place.0);
                self.got(place, &x.ty)
            }
            Kind::List(items) => {
                let first = self.row(items.iter());
                self.give(first, items.iter());
                let place = self.result(to);
                let args = [
                    self.address(Spot::Cell(first)),
                    self.int(items.len() as i64),
                    self.address(place.0),
                ];
                self.outside(support::list as *const (), &args, None);
                self.got(place, &x.ty)
            }
            Kind::Dict(items) => {
                let values = || items.iter().map(|(_, x)| x);
                let first = self.row(values());
                self.give(first, values());
                let names = items.iter().map(|(k, _)| k.clone());
                let mut names: support::Names = names.zip(0..).collect();
                names.sort_unstable();
                let names = self.shared.kept.keep(names);
                let place = self.result(to);
                let args = [
                    self.int(names),
                    self.address(Spot::Cell(first)),
                    self.address(place.0),
                ];
                self.outside(support::dict as *const (), &args, None);
                self.got(place, &x.ty)
            }
            Kind::Math(f, x) => {
                let x = self.number(x);
                Got::Number(self.math(*f, x))
            }
            Kind::Power(p) if matches!(p[1].kind, Kind::Const(Value::F64(2.))) => {
                let x = self.number(&p[0]);
                Got::Number(self.b.ins().fmul(x, x))
            }
            Kind::Power(p) => {
                let args = [self.number(&p[0]), self.number(&p[1])];
                let f = power as extern "C" fn(f64, f64) -> f64;
                Got::Number(
                    self.outside(f as *const (), &args, Some(F64))
                        .expect("a number"),
                )
            }
            Kind::Whole(x, nearest) => {
                let x = self.number(x);
                Got::Number(self.whole(x, *nearest))
            }
            Kind::Random => Got::Number(self.random()),
            Kind::Call(u, args, checks) => self.call_unit(*u, args, checks, to),
            Kind::Checked(t, a)
                if let Kind::AnyCalc(op, p) = &a.kind
                    && matches!(x.ty, Ty::Int | Ty::Real) =>
            {
                Got::Number(self.number_calc(*op, p, t, &x.ty))
            }
            Kind::Checked(t, a) => {
                let got = self.eval(a, None);
                let own = match got {
                    Got::Own(c) => Some(c),
                    _ => None,
                };
                let s = self.settle(got, &a.ty);
                self.check(s, t);
                match (own, self.lent(s, &x.ty)) {
                    (Some(c), Got::Lent(_)) => Got::Own(c),
                    (_, got) => got,
                }
            }
            Kind::Attempt(a) => self.attempt(a, to, &x.ty),
            Kind::Take(place) => {
                let from = self.source(place);
                let words = self.take(&from, &x.ty);
                let c = self.cell();
                self.write(words, Spot::Cell(c));
                self.own(c, &x.ty);
                Got::Own(c)
            }
            Kind::Changed(f, a, rest) => {
                let c = self.cell();
                if let Kind::Take(place) = &a.kind {
                    let from = self.source(place);
                    self.change(f, &a.ty, rest, &x.ty, |e| {
                        let words = e.take(&from, &a.ty);
                        e.write(words, Spot::Cell(c));
                        e.own(c, &x.ty);
                        Spot::Cell(c)
                    })
                } else {
                    self.into(a, Spot::Cell(c));
                    self.own(c, &a.ty);
                    self.change(f, &a.ty, rest, &x.ty, |e| {
                        if a.ty != x.ty {
                            e.disown(c);
                            e.own(c, &x.ty)
                        }
                        Spot::Cell(c)
                    })
                }
                Got::Own(c)
            }
            Kind::AnyCalc(op, p) => self.any_calc(*op, p, to),
            Kind::AnyTest(test, p) => Got::Number(self.any_test(*test, p)),
            Kind::AnyIndex(p) | Kind::AnyField(p) => {
                let a = self.value(&p[0]);
                let as_field = matches!(x.kind, Kind::AnyField(_));
                let part = self.any_part(a, &p[0].ty, &p[1], as_field);
                Got::Lent(Spot::At(part.at, 0))
            }
            Kind::Column(f, a, key) => {
                let a = self.value(a);
                let a = self.address(a);
                let f = self.named(f, None);
                let key = self.shared.kept.keep(key.clone());
                let key = self.int(key);
                let place = self.result(to);
                let args = [self.ctx(), f, a, key, self.address(place.0)];
                let ok = self.ask(support::column as *const (), &args);
                self.must(ok);
                self.got(place, &x.ty)
            }
            Kind::Outside(f, args) => {
                let from = self.look(args);
                let gives = kind(&x.ty);
                let f = self.named(f, gives);
                let place = self.result(to);
                let count = self.int(args.len() as i64);
                let args = [self.ctx(), f, from, count, self.address(place.0)];
                let ok = self.ask(support::outside as *const (), &args);
                self.must(ok);
                self.got(place, &x.ty)
            }
            Kind::Interpret(f, args) => {
                let from = self.look(args);
                let f = self.named(f, None);
                let place = self.result(to);
                let count = self.int(args.len() as i64);
                let out = self.address(place.0);
                let args = [self.ctx(), f, from, count, out, self.depth];
                let ok = self.ask(support::interpret as *const (), &args);
                self.must(ok);
                self.got(place, &x.ty)
            }
            Kind::Caller(..) => unreachable!("only in whole programs"),
            Kind::Dead(parts) => {
                for x in parts {
                    if self.open {
                        self.eval(x, None);
                    }
                }
                Got::Nothing
            }
        }
    }
    fn attempt(&mut self, x: &'e Node, to: Option<Spot>, ty: &Ty) -> Got {
        let place = self.result(to);
        let out = self.address(place.0);
        let value = Spot::Cell(self.cell());
        let (caught, done) = (self.cold(), self.block());
        let (outer, open) = (self.live, self.open);
        let facts = self.facts.clone();
        self.attempts(1);
        self.keep(What::Attempt, Some(caught));
        let start = self.live;
        self.into(x, value);
        if self.open {
            self.drop_to(start);
            self.attempts(-1);
            let value = self.address(value);
            self.outside(support::worked as *const (), &[value, out], None);
        }
        self.leave(done);
        self.live = outer;
        self.enter(caught);
        self.attempts(-1);
        let ctx = self.ctx();
        self.outside(support::caught as *const (), &[ctx, out], None);
        self.go(done);
        self.enter(done);
        self.open = open;
        self.facts = facts;
        self.got(place, ty)
    }
    /// Inside of an `attempt` errors do not say where they come from.
    fn attempts(&mut self, more: i64) {
        let ctx = self.ctx();
        let vm = self.b.ins().load(I64, FLAGS, ctx, support::VM);
        let n = self.b.ins().load(I64, FLAGS, vm, support::ATTEMPTS);
        let n = self.b.ins().iadd_imm_s(n, more);
        self.b.ins().store(FLAGS, n, vm, support::ATTEMPTS);
    }
    /// The block of a new struct.
    fn make(&mut self, id: usize, args: &'e [Node], checks: &[Option<Rc<str>>]) -> V {
        // Numbers stay in registers. All others wait in cells, because the next one may fail.
        let mut parts = vec![];
        for x in args {
            parts.push(if counted(&x.ty) {
                let c = self.cell();
                self.into(x, Spot::Cell(c));
                self.own(c, &x.ty);
                Err(c)
            } else {
                match self.eval(x, None) {
                    Got::Number(v) => Ok(Some(v)),
                    _ => Ok(None),
                }
            })
        }
        for ((part, x), t) in parts.iter().zip(args).zip(checks) {
            if let Some(t) = t {
                let s = match part {
                    Err(c) => Spot::Cell(*c),
                    Ok(v) => {
                        let s = Spot::Cell(self.cell());
                        self.write_number(*v, &x.ty, s);
                        s
                    }
                };
                self.check(s, t)
            }
        }
        let schema = self.program.types.records[id].schema.clone();
        let p = self.new_block(schema.shape);
        for ((part, x), place) in parts.iter().zip(args).zip(&schema.places) {
            let to = Spot::At(p, (support::FIELDS + place * CELL) as i32);
            match part {
                Err(c) => {
                    let words = self.words(Spot::Cell(*c), &x.ty);
                    self.write(words, to)
                }
                Ok(v) => self.write_number(*v, &x.ty, to),
            }
        }
        for c in parts.iter().rev().filter_map(|p| p.as_ref().err()) {
            self.disown(*c)
        }
        p
    }
    /// The address of what a call outside needs to know.
    fn named(&mut self, name: &Rc<str>, gives: Option<i64>) -> V {
        let at = self.shared.kept.keep(Outside {
            name: Word::from(&**name),
            way: Way::to(name),
            line: self.line,
            gives,
        });
        self.int(at)
    }
    /// A value must have this type.
    fn check(&mut self, s: Spot, t: &Rc<str>) {
        let kind = match &**t {
            "Int" => Some(tag::INT),
            "Float64" => Some(tag::REAL),
            "Bool" => Some(tag::BOOL),
            "String" => Some(tag::TEXT),
            "Array" => Some(tag::LIST),
            _ => None,
        };
        let next = self.block();
        if let Some(kind) = kind {
            let first = self.tag(s);
            let same = self.b.ins().icmp_imm_u(IntCC::Equal, first, kind);
            let other = self.cold();
            self.b.ins().brif(same, next, &[], other, &[]);
            self.enter(other)
        }
        let t = self.shared.kept.keep(t.clone());
        let args = [
            self.ctx(),
            self.address(s),
            self.int(t),
            self.int(self.line as i64),
        ];
        let ok = self.ask(support::check as *const (), &args);
        let end = self.end(self.live);
        self.b.ins().brif(ok, next, &[], end, &[]);
        self.enter(next)
    }
    /// Where the value of a name in a Dict is.
    fn lookup(&mut self, dict: Spot, key: &'e Node, as_field: bool) -> Spot {
        if let Some(name) = loose::text(key) {
            return self.known_name(dict, name, as_field);
        }
        let key = self.value(key);
        let args = [
            self.ctx(),
            self.address(dict),
            self.address(key),
            self.int(2 * self.line as i64 + i64::from(as_field)),
        ];
        let at = self.ask(support::lookup as *const (), &args);
        self.must(at);
        Spot::At(at, 0)
    }
    /// Where a field of a struct is.
    fn field_of(&mut self, s: Spot, record: usize, field: usize) -> Spot {
        let place = self.program.types.records[record].schema.places[field];
        let p = self.word(s);
        Spot::At(p, (support::FIELDS + place * CELL) as i32)
    }
    /// Whether elements can be read right from the memory of an array that is stored in this
    /// way. Nothing is missing in an array of numbers, even if there is room for that.
    fn readable(&mut self, how: V, elem: &Ty) -> V {
        let test = match storage(elem) {
            stored::INT => return self.b.ins().icmp_imm_u(IntCC::UnsignedLessThan, how, 2),
            stored::REAL => IntCC::UnsignedGreaterThanOrEqual,
            _ => IntCC::Equal,
        };
        self.b.ins().icmp_imm_u(test, how, storage(elem))
    }
    /// The address of an element.
    fn place(&mut self, data: V, i: V, elem: &Ty) -> V {
        let shift = match storage(elem) {
            stored::BOOL => return self.b.ins().iadd(data, i),
            stored::MIXED => 4,
            _ => 3,
        };
        let far = self.b.ins().ishl_imm_u(i, shift);
        self.b.ins().iadd(data, far)
    }
    fn element(&mut self, list: Spot, i: V, ty: &Ty) -> Got {
        let p = self.word(list);
        self.element_in(p, list, i, ty).0
    }
    /// An element of the array in a block, and whether it is there and not a copy.
    fn element_in(&mut self, p: V, list: Spot, i: V, ty: &Ty) -> (Got, V) {
        let at = self.shared.layout;
        let how = self.b.ins().uload8(I64, FLAGS, p, at.stored);
        let len = self.b.ins().load(I64, FLAGS, p, at.len);
        let data = self.b.ins().load(I64, FLAGS, p, at.data);
        let inside = self.b.ins().icmp(IntCC::UnsignedLessThan, i, len);
        if *ty == Ty::Any {
            let part = self.loose_element([how, data, i], Some(inside), list);
            return (Got::Lent(Spot::At(part.at, 0)), part.there);
        }
        let plain = self.readable(how, ty);
        let good = self.b.ins().band(inside, plain);
        let slow = |e: &mut Self, out| e.element_outside(list, i, out);
        (self.element_of(good, data, i, ty, slow), good)
    }
    /// Puts an element at an address, where nobody has to end it. Gives zero if it fails.
    fn element_outside(&mut self, list: Spot, i: V, out: V) -> V {
        let line = self.int(self.line as i64);
        let args = [self.ctx(), self.address(list), i, out, line];
        self.ask(support::element as *const (), &args)
    }
    /// An element, if `good` right from the memory of the array. `other` is for all others
    /// and does the same as `element_outside`.
    fn element_of(
        &mut self,
        good: V,
        data: V,
        i: V,
        ty: &Ty,
        other: impl FnOnce(&mut Self, V) -> V,
    ) -> Got {
        let (fast, slow, done) = (self.block(), self.cold(), self.block());
        let r = register(ty);
        let answer = self.b.append_block_param(done, r.unwrap_or(I64));
        self.b.ins().brif(good, fast, &[], slow, &[]);
        self.enter(fast);
        let from = self.place(data, i, ty);
        let x = match r {
            Some(r) => self.b.ins().load(r, FLAGS, from, 0),
            None => from,
        };
        self.b.ins().jump(done, &[x.into()]);
        self.enter(slow);
        let c = Spot::Cell(self.cell());
        let out = self.address(c);
        let ok = other(self, out);
        self.must(ok);
        let x = match r {
            Some(r) => self.load(r, c, 8),
            None => out,
        };
        self.b.ins().jump(done, &[x.into()]);
        self.enter(done);
        match r {
            Some(_) => Got::Number(answer),
            None if *ty == Ty::Unit => Got::Nothing,
            None => Got::Lent(Spot::At(answer, 0)),
        }
    }
    fn call_unit(
        &mut self,
        u: usize,
        args: &'e [Node],
        checks: &[Option<Rc<str>>],
        to: Option<Spot>,
    ) -> Got {
        enum Passed {
            Number(V),
            /// The unit looks at it there.
            Lent(Spot),
            /// The unit takes it, from a cell of its own.
            Own(usize),
            Last(Source),
            Shared(Spot),
        }
        let unit = &self.program.units[u].unit;
        let mut passed = vec![];
        for (i, (x, t)) in args.iter().zip(&unit.args).enumerate() {
            passed.push(if register(t).is_some() && checks[i].is_none() {
                Passed::Number(self.number(x))
            } else if !self.keeps[u][i] {
                // What it gives may be a part of this.
                if let Kind::Var(v) = x.kind
                    && counted(&unit.result)
                {
                    self.lend_rows(v)
                }
                Passed::Lent(self.seen(x))
            } else if !unit.takes[i] {
                Passed::Lent(self.value(x))
            } else if let Kind::Take(place) = &x.kind {
                Passed::Last(self.source(place))
            } else {
                match self.eval(x, None) {
                    Got::Own(c) => Passed::Own(c),
                    got => Passed::Shared(self.settle(got, &x.ty)),
                }
            })
        }
        let most = fast::DEEPEST as i64;
        let deep = self
            .b
            .ins()
            .icmp_imm_s(IntCC::SignedGreaterThanOrEqual, self.depth, most);
        self.fault_if(deep, fault::DEEP);
        for (x, t) in passed.iter().zip(checks) {
            let Some(t) = t else { continue };
            match x {
                Passed::Number(_) => {}
                Passed::Lent(s) | Passed::Shared(s) => self.check(*s, t),
                Passed::Own(c) => self.check(Spot::Cell(*c), t),
                Passed::Last(from) => self.check(from.at, t),
            }
        }
        // All arguments are there, so nobody needs their old places any more.
        let mut words = vec![];
        for ((x, a), t) in passed.into_iter().zip(args).zip(&unit.args) {
            let new = match x {
                Passed::Number(x) => {
                    words.push(x);
                    continue;
                }
                Passed::Lent(s) => {
                    match register(t) {
                        Some(r) => words.push(self.load(r, s, 8)),
                        None if *t == Ty::Unit => {}
                        None => words.push(self.address(s)),
                    }
                    continue;
                }
                // What is left in a variable must have its type.
                Passed::Last(Source {
                    at,
                    around,
                    real: None,
                }) if around.is_empty() && (*t != Ty::Any || a.ty == Ty::Any) => {
                    words.push(self.address(at));
                    continue;
                }
                Passed::Own(c) => {
                    self.disown(c);
                    self.own(c, t);
                    words.push(self.address(Spot::Cell(c)));
                    continue;
                }
                Passed::Last(from) => self.take(&from, &a.ty),
                Passed::Shared(s) => {
                    let words = self.words(s, &a.ty);
                    self.share(words, &a.ty);
                    words
                }
            };
            let c = self.cell();
            self.write(new, Spot::Cell(c));
            self.own(c, t);
            words.push(self.address(Spot::Cell(c)))
        }
        let place = counted(&unit.result).then(|| self.result(to));
        if let Some((s, _)) = place {
            words.push(self.address(s))
        }
        words.push(self.b.ins().iadd_imm_s(self.depth, 1));
        let id = self.ids[u].expect("the unit has a function");
        let (module, b) = (&mut *self.module, &mut self.b);
        let new = || module.declare_func_in_func(id, b.func);
        let f = *self.called.entry(u).or_insert_with(new);
        let call = self.b.ins().call(f, &words);
        let results = self.b.inst_results(call).to_vec();
        let (next, bad) = (self.block(), self.cold());
        self.b.ins().brif(results[0], next, &[], bad, &[]);
        self.enter(bad);
        let name = &*unit.name;
        let own = self.program.function(name).clone();
        let own_at = std::ptr::from_ref(&*own).expose_provenance();
        self.shared.kept.keep(own);
        let args = [
            self.ctx(),
            self.int(self.line as i64),
            self.int(own_at as i64),
        ];
        self.outside(support::passed as *const (), &args, None);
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

    // Values that nobody needs any more.
    /// Finds a value that will be taken away.
    fn source(&mut self, x: &'e Node) -> Source {
        if let Kind::Var(v) = x.kind {
            self.lose(v)
        }
        self.lose_rows(x);
        self.holder(x)
    }
    /// The same for a value of which only a part may be taken away.
    fn holder(&mut self, x: &'e Node) -> Source {
        match &x.kind {
            Kind::Var(v) => Source {
                at: self.variable(*v),
                around: vec![],
                real: None,
            },
            Kind::Field(a, i) => {
                let Ty::Struct(id) = a.ty else {
                    unreachable!("only structs have fields")
                };
                let mut from = self.holder(a);
                from.around.push(self.word(from.at));
                from.at = self.field_of(from.at, id, *i);
                from
            }
            Kind::Element(p) => {
                let mut from = self.holder(&p[0]);
                let i = self.number(&p[1]);
                let block = self.word(from.at);
                let seen = match p[0].kind {
                    Kind::Var(v) => self.element_seen(v, i, &x.ty),
                    _ => None,
                };
                let (got, there) =
                    seen.unwrap_or_else(|| self.element_in(block, from.at, i, &x.ty));
                from.around.push(block);
                from.at = self.settle(got, &x.ty);
                from.real = Some(match from.real {
                    Some(all) => self.b.ins().band(all, there),
                    None => there,
                });
                from
            }
            Kind::Lookup(p, as_field) => {
                let mut from = self.holder(&p[0]);
                from.around.push(self.word(from.at));
                from.at = self.lookup(from.at, &p[1], *as_field);
                from
            }
            Kind::AnyIndex(p) | Kind::AnyField(p) => {
                let mut from = if counted(&p[0].ty) {
                    self.holder(&p[0])
                } else {
                    // Asking a number for a part always fails.
                    Source {
                        at: self.value(&p[0]),
                        around: vec![],
                        real: None,
                    }
                };
                let as_field = matches!(x.kind, Kind::AnyField(_));
                let part = self.any_part(from.at, &p[0].ty, &p[1], as_field);
                // Numbers have no parts, so this is the address of a block.
                from.around.push(self.word(from.at));
                from.at = Spot::At(part.at, 0);
                from.real = Some(match from.real {
                    Some(all) => self.b.ins().band(all, part.there),
                    None => part.there,
                });
                from
            }
            _ => unreachable!("{x:?} is no place"),
        }
    }
    /// Takes the value away and leaves an empty one there. When somebody else may see that,
    /// the value gets one owner more instead. Gives its words, which nobody ends if the
    /// program fails now.
    fn take(&mut self, from: &Source, ty: &Ty) -> [V; 2] {
        let words = self.words(from.at, ty);
        let mut alone = from.real;
        for &block in &from.around {
            let owners = self.b.ins().load(I64, FLAGS, block, 0);
            let one = self.b.ins().icmp_imm_u(IntCC::Equal, owners, 1);
            alone = Some(match alone {
                Some(all) => self.b.ins().band(all, one),
                None => one,
            })
        }
        let Some(alone) = alone else {
            self.leave_empty(from.at, ty);
            return words;
        };
        let (yes, no, done) = (self.block(), self.block(), self.block());
        self.b.ins().brif(alone, yes, &[], no, &[]);
        self.enter(yes);
        self.leave_empty(from.at, ty);
        self.go(done);
        self.enter(no);
        self.share(words, ty);
        self.go(done);
        self.enter(done);
        words
    }
    /// Puts an empty value in place of one that somebody else has now.
    fn leave_empty(&mut self, s: Spot, ty: &Ty) {
        match self.shared.empty(ty, self.program.types) {
            Some(block) => {
                let block = self.int(block);
                let owners = self.b.ins().load(I64, FLAGS, block, 0);
                let owners = self.b.ins().iadd_imm_s(owners, 1);
                self.b.ins().store(FLAGS, owners, block, 0);
                // It has the same kind as the old one.
                self.store(block, s, 8)
            }
            None => self.write_number(None, &Ty::Unit, s),
        }
    }
    /// Changes a value as this function, or `+`, would change a copy of it. Asks for its
    /// place when all other arguments are there. `ty` is the type that it has afterwards.
    fn change(
        &mut self,
        f: &Rc<str>,
        old: &Ty,
        rest: &'e [Node],
        ty: &Ty,
        place: impl FnOnce(&mut Self) -> Spot,
    ) {
        match (&**f, old, rest) {
            ("push", _, [x]) => self.push_to(old, x, ty, None, place),
            ("set_at", _, [i, x]) => self.set_in(old, [i, x], ty, None, place),
            ("put", _, [k, x]) => self.put_in(old, [k, x], place),
            ("slice", Ty::List(_), [a, b]) => {
                let (a, b) = (self.number(a), self.number(b));
                let to = place(self);
                let line = self.int(self.line as i64);
                let args = [self.ctx(), self.address(to), a, b, line];
                let ok = self.ask(support::cut as *const (), &args);
                self.must(ok)
            }
            ("+", Ty::Text, pieces) => {
                let from = self.look(pieces);
                let to = place(self);
                let args = [self.address(to), from, self.int(pieces.len() as i64)];
                self.outside(support::extend as *const (), &args, None);
            }
            _ => {
                let from = self.row(rest.iter());
                let to = place(self);
                let from = self.address(Spot::Cell(from));
                self.update(f, to, from, rest.len())
            }
        }
    }
    /// `+` for a value of any type, or something that always fails.
    fn update(&mut self, f: &Rc<str>, to: Spot, from: V, count: usize) {
        let f = self.named(f, None);
        let count = self.int(count as i64);
        let args = [self.ctx(), f, self.address(to), from, count];
        let ok = self.ask(support::update as *const (), &args);
        self.must(ok)
    }
    // Numbers.
    fn compare(&mut self, ty: &Ty, test: Test, a: V, b: V) -> V {
        if *ty == Ty::Real {
            // With NaN all of these are false, except NotEqual.
            let test = match test {
                Test::Less => FloatCC::LessThan,
                Test::LessEqual => FloatCC::LessThanOrEqual,
                Test::Greater => FloatCC::GreaterThan,
                Test::GreaterEqual => FloatCC::GreaterThanOrEqual,
                Test::Equal => FloatCC::Equal,
                Test::NotEqual => FloatCC::NotEqual,
            };
            return self.b.ins().fcmp(test, a, b);
        }
        let test = match test {
            Test::Less => IntCC::SignedLessThan,
            Test::LessEqual => IntCC::SignedLessThanOrEqual,
            Test::Greater => IntCC::SignedGreaterThan,
            Test::GreaterEqual => IntCC::SignedGreaterThanOrEqual,
            Test::Equal => IntCC::Equal,
            Test::NotEqual => IntCC::NotEqual,
        };
        self.b.ins().icmp(test, a, b)
    }
    /// Checked like i64::checked_*, unless the limits of both sides say that all goes well.
    fn integer(&mut self, op: Op, [x, y]: [V; 2], [a, b]: [Limits; 2]) -> V {
        let constant = (b.least == b.most).then_some(b.least);
        if let Op::Div | Op::Rem = op {
            self.fault_unless(!b.has(0), fault::ZERO, |e| {
                e.b.ins().icmp_imm_s(IntCC::Equal, y, 0)
            });
            // i64::MIN / -1 does not fit, and the CPU may stop the program.
            self.fault_unless(!a.has(i64::MIN) || !b.has(-1), fault::OVERFLOW, |e| {
                let least = e.b.ins().icmp_imm_s(IntCC::Equal, x, i64::MIN);
                let minus = e.b.ins().icmp_imm_s(IntCC::Equal, y, -1);
                e.b.ins().band(least, minus)
            });
            let bits = constant.filter(|c| a.least >= 0 && c.count_ones() == 1 && *c > 0);
            return match (op, bits) {
                (Op::Div, Some(c)) => self.b.ins().ushr_imm_u(x, i64::from(c.trailing_zeros())),
                (Op::Div, None) => self.b.ins().sdiv(x, y),
                (_, Some(c)) => self.b.ins().band_imm_u(x, c - 1),
                _ => self.b.ins().srem(x, y),
            };
        }
        let fits = Limits::of(op, a, b).1;
        if fits && !cfg!(test) {
            return match op {
                Op::Add => self.b.ins().iadd(x, y),
                Op::Sub => self.b.ins().isub(x, y),
                _ => self.b.ins().imul(x, y),
            };
        }
        let (v, over) = checked(&mut self.b, op, x, y, constant);
        self.fault_unless(fits, fault::OVERFLOW, |_| over);
        v
    }
    /// An error if a test says so, which nobody needs to ask when all goes well for sure.
    fn fault_unless(&mut self, sure: bool, what: i64, test: impl FnOnce(&mut Self) -> V) {
        if !sure {
            let bad = test(self);
            self.fault_if(bad, what)
        } else if cfg!(test) {
            let bad = test(self);
            self.never(bad)
        }
    }
    fn real(&mut self, op: Op, x: V, y: V) -> V {
        if let Op::Div | Op::Rem = op {
            // True for -0.0 too, false for NaN.
            let zero = self.b.ins().f64const(0.);
            let zero = self.b.ins().fcmp(FloatCC::Equal, y, zero);
            self.fault_if(zero, fault::ZERO)
        }
        match op {
            Op::Add => self.b.ins().fadd(x, y),
            Op::Sub => self.b.ins().fsub(x, y),
            Op::Mul => self.b.ins().fmul(x, y),
            Op::Div => self.b.ins().fdiv(x, y),
            Op::Rem => {
                let f = remainder as extern "C" fn(f64, f64) -> f64;
                self.outside(f as *const (), &[x, y], Some(F64))
                    .expect("a number")
            }
        }
    }
    fn math(&mut self, f: Math, x: V) -> V {
        let f: extern "C" fn(f64) -> f64 = match f {
            Math::Real => return x,
            Math::Abs => return self.b.ins().fabs(x),
            Math::Sqrt => return self.b.ins().sqrt(x),
            Math::Sin => sin,
            Math::Cos => cos,
            Math::Exp => exp,
            Math::Log => log,
        };
        self.outside(f as *const (), &[x], Some(F64))
            .expect("a number")
    }
    fn whole(&mut self, x: V, nearest: bool) -> V {
        // So large that they have no fraction, so the limits are the same before and after
        // rounding. NaN is not between them either.
        let least = self.b.ins().f64const(-9223372036854775808.0);
        let most = self.b.ins().f64const(9223372036854775808.0);
        let least = self.b.ins().fcmp(FloatCC::GreaterThanOrEqual, x, least);
        let most = self.b.ins().fcmp(FloatCC::LessThan, x, most);
        let fits = self.b.ins().band(least, most);
        let (next, bad) = (self.block(), self.cold());
        self.b.ins().brif(fits, next, &[], bad, &[]);
        self.enter(bad);
        let args = [self.ctx(), x, self.int(self.line as i64)];
        self.outside(support::not_whole as *const (), &args, None);
        let end = self.end(self.live);
        self.go(end);
        self.enter(next);
        let x = if nearest {
            let f = round as extern "C" fn(f64) -> f64;
            self.outside(f as *const (), &[x], Some(F64))
                .expect("a number")
        } else {
            x
        };
        self.b.ins().fcvt_to_sint_sat(I64, x)
    }
    /// The steps of `math::random`.
    fn random(&mut self) -> V {
        let ctx = self.ctx();
        let vm = self.b.ins().load(I64, FLAGS, ctx, support::VM);
        let state = self.b.ins().load(I64, FLAGS, vm, support::RNG);
        let step = self.int(0x9e3779b97f4a7c15_u64 as i64);
        let state = self.b.ins().iadd(state, step);
        self.b.ins().store(FLAGS, state, vm, support::RNG);
        let mut z = state;
        for (by, times) in [
            (30, Some(0xbf58476d1ce4e5b9_u64)),
            (27, Some(0x94d049bb133111eb)),
            (31, None),
        ] {
            let high = self.b.ins().ushr_imm_u(z, by);
            z = self.b.ins().bxor(z, high);
            if let Some(times) = times {
                let times = self.int(times as i64);
                z = self.b.ins().imul(z, times)
            }
        }
        z = self.b.ins().ushr_imm_u(z, 11);
        let x = self.b.ins().fcvt_from_sint(F64, z);
        let all = self.b.ins().f64const(9007199254740992.);
        self.b.ins().fdiv(x, all)
    }
}

// Statements.
impl<'e> Emit<'e, '_, '_> {
    fn whole_function(&mut self, params: &[V]) {
        let mut params = params.iter().copied();
        for (i, t) in self.unit.args.iter().enumerate() {
            self.homes[i] = match register(t) {
                _ if *t == Ty::Unit => Home::Nothing,
                Some(r) => {
                    let var = self.b.declare_var(r);
                    let x = params.next().expect("a parameter");
                    self.b.def_var(var, x);
                    Home::Number(var)
                }
                None => Home::Value(Spot::At(params.next().expect("a parameter"), 0)),
            };
            self.view(i)
        }
        if counted(&self.unit.result) {
            self.out = params.next()
        }
        self.depth = params.next().expect("the depth");
        self.steps(&self.unit.body);
        if self.open {
            self.answer(Got::Nothing, &Ty::Unit)
        } else {
            self.b.ins().trap(TrapCode::unwrap_user(1));
        }
        self.enter(self.failed);
        self.back(0, None)
    }
    /// The end of a function.
    fn back(&mut self, ok: i64, x: Option<V>) {
        let ok = self.b.ins().iconst(I32, ok);
        let mut all = vec![ok];
        if register(&self.unit.result).is_some() {
            let x = x.unwrap_or_else(|| self.zero(&self.unit.result));
            all.push(x)
        }
        self.b.ins().return_(&all);
    }
    /// Leaves with an answer. Nothing goes on from here.
    fn answer(&mut self, got: Got, ty: &Ty) {
        if self.frame.is_some() || counted(&self.unit.result) {
            let out = Spot::At(self.out.expect("a place for the answer"), 0);
            match got {
                Got::Number(v) => self.write_number(Some(v), ty, out),
                Got::Nothing => self.write_number(None, ty, out),
                // It is there already.
                _ => {}
            }
            self.drop_to(None);
            if self.frame.is_some() {
                self.leave_loop(ANSWER)
            } else {
                self.back(1, None)
            }
        } else {
            self.drop_to(None);
            let x = match got {
                Got::Number(v) => Some(v),
                _ => None,
            };
            self.back(1, x)
        }
        self.closed()
    }
    fn whole_loop(&mut self, params: &[V]) {
        let [frame, from, to, depth] = *params else {
            unreachable!("a loop has four parameters")
        };
        self.frame = Some(frame);
        self.given = [from, to];
        self.depth = depth;
        let around = self.unit.vars.iter().enumerate().filter(|(_, v)| v.outer);
        let around: Vec<_> = around.map(|(i, v)| (i, v.ty.clone())).collect();
        for (at, (i, ty)) in around.iter().enumerate() {
            let s = Spot::At(frame, (at * CELL) as i32);
            self.homes[*i] = match register(ty) {
                Some(r) => {
                    let var = self.b.declare_var(r);
                    let x = self.load(r, s, 8);
                    self.b.def_var(var, x);
                    Home::Number(var)
                }
                None => Home::Value(s),
            };
            self.view(*i)
        }
        let out = (around.len() * CELL) as i64;
        self.out = Some(self.b.ins().iadd_imm_s(frame, out));
        self.steps(&self.unit.body);
        if self.open {
            self.leave_loop(DONE)
        } else {
            self.b.ins().trap(TrapCode::unwrap_user(1));
        }
        self.enter(self.failed);
        self.leave_loop(FAILED)
    }
    /// Puts the numbers back into the variables around the loop.
    fn leave_loop(&mut self, status: i32) {
        let frame = self.frame.expect("a loop has variables around it");
        let around = self.unit.vars.iter().enumerate().filter(|(_, v)| v.outer);
        let around: Vec<_> = around.map(|(i, v)| (i, v.written)).collect();
        for (at, (i, written)) in around.into_iter().enumerate() {
            if let Home::Number(var) = self.homes[i]
                && written
            {
                let x = self.b.use_var(var);
                self.store(x, Spot::At(frame, (at * CELL) as i32), 8)
            }
        }
        let status = self.int(i64::from(status));
        self.b.ins().return_(&[status]);
    }
    fn steps(&mut self, steps: &'e [Step]) {
        for (line, act) in steps {
            if !self.open {
                break;
            }
            self.line = *line;
            self.act(act)
        }
    }
    /// A block with variables of its own.
    fn scope(&mut self, steps: &'e [Step]) {
        let mark = self.mark();
        self.steps(steps);
        self.clear(mark)
    }
    fn act(&mut self, act: &'e Act) {
        match act {
            Act::Let(v, x) => self.new_variable(*v, x),
            Act::Eval(x) => {
                let mark = self.mark();
                self.eval(x, None);
                self.clear(mark)
            }
            Act::Assign(v, x) => {
                let mark = self.mark();
                // `x = slice(x, ...)` changes the variable itself.
                if let Kind::Changed(f, a, rest) = &x.kind
                    && let Kind::Take(place) = &a.kind
                    && matches!(place.kind, Kind::Var(from) if from == *v)
                    && a.ty != Ty::Any
                {
                    let to = self.variable(*v);
                    self.change(f, &a.ty, rest, &x.ty, |_| to);
                    self.refresh(*v);
                    self.facts.lose(*v);
                    return self.clear(mark);
                }
                match self.homes[*v] {
                    Home::Nothing => {
                        self.eval(x, None);
                    }
                    Home::Number(var) => {
                        let limits = self.facts.limits(x);
                        let x = self.number(x);
                        if self.open {
                            self.b.def_var(var, x)
                        }
                        self.facts.set(*v, limits)
                    }
                    Home::Value(s) => {
                        let ty = self.unit.vars[*v].ty.clone();
                        let words = self.taken(x);
                        if self.open {
                            self.drop_value(s, &ty);
                            self.write(words, s);
                            self.refresh(*v)
                        }
                        self.facts.lose(*v)
                    }
                    Home::Lent(_) => unreachable!("it cannot change"),
                }
                self.clear(mark)
            }
            Act::AssignAny(v, x) => {
                let mark = self.mark();
                let to = self.variable(*v);
                self.assign_any(to, x);
                self.facts.lose(*v);
                self.clear(mark)
            }
            Act::Push(v, x) => {
                let mark = self.mark();
                let (to, ty) = (self.variable(*v), self.unit.vars[*v].ty.clone());
                self.push_to(&ty, x, &ty, Some(*v), |_| to);
                self.facts.lose(*v);
                self.clear(mark)
            }
            Act::SetAt(v, i, x) if let Some(new) = Inside::of(*v, i, x) => {
                let mark = self.mark();
                self.set_inside(*v, i, new);
                self.clear(mark)
            }
            Act::SetAt(v, i, x) => {
                let mark = self.mark();
                let (to, ty) = (self.variable(*v), self.unit.vars[*v].ty.clone());
                self.set_in(&ty, [i, x], &ty, Some(*v), |_| to);
                self.facts.lose(*v);
                self.clear(mark)
            }
            Act::Put(v, k, x) => {
                let mark = self.mark();
                let (to, ty) = (self.variable(*v), self.unit.vars[*v].ty.clone());
                self.put_in(&ty, [k, x], |_| to);
                self.facts.lose(*v);
                self.clear(mark)
            }
            Act::Append(v, pieces) => {
                let mark = self.mark();
                let to = self.variable(*v);
                let from = self.look(pieces);
                let args = [self.address(to), from, self.int(pieces.len() as i64)];
                self.outside(support::append as *const (), &args, None);
                self.facts.lose(*v);
                self.clear(mark)
            }
            Act::Update(v, op, args) => {
                let mark = self.mark();
                let to = match self.homes[*v] {
                    Home::Value(s) => s,
                    // It always fails, with an error about the value.
                    home => {
                        let x = match home {
                            Home::Number(var) => Some(self.b.use_var(var)),
                            _ => None,
                        };
                        let to = Spot::Cell(self.cell());
                        self.write_number(x, &self.unit.vars[*v].ty, to);
                        to
                    }
                };
                let from = self.look(args);
                self.update(op, to, from, args.len());
                self.refresh(*v);
                self.facts.lose(*v);
                self.clear(mark)
            }
            Act::If(c, a, b) => {
                let (yes, no, done) = (self.block(), self.block(), self.block());
                let mut after: Option<Facts> = None;
                let [first, second] = self.branch(c, yes, no);
                for (start, steps, facts) in [(yes, a, first), (no, b, second)] {
                    self.enter(start);
                    self.open = true;
                    self.facts = facts;
                    self.scope(steps);
                    if self.leave(done) {
                        let facts = self.facts.clone();
                        after = Some(match after {
                            Some(other) => facts.join(&other),
                            None => facts,
                        })
                    }
                }
                self.enter(done);
                self.open = after.is_some();
                if let Some(facts) = after {
                    self.facts = facts
                }
            }
            Act::While(c, b) => {
                let (rows, always) = self.rounds(None, Some(c), b);
                let (round, next, end) = (self.block(), self.block(), self.block());
                self.go(next);
                self.enter(next);
                let [inside, after] = self.branch(c, round, end);
                self.enter(round);
                self.facts = inside;
                let broken = self.around(next, end, b);
                self.leave(next);
                self.enter(end);
                self.open = true;
                self.facts = if broken { always } else { after };
                self.facts.keep_rows(rows)
            }
            Act::For(v, a, z, b) => {
                let mark = self.mark();
                let (from, to) = (self.number(a), self.number(z));
                self.clear(mark);
                let i = self.b.declare_var(I64);
                self.b.def_var(i, from);
                self.homes[*v] = Home::Number(i);
                let limits = Limits {
                    least: self.facts.limits(a).least,
                    most: self.facts.limits(z).most.saturating_sub(1),
                };
                let (rows, always) = self.rounds(Some(*v), None, b);
                self.facts.set(*v, limits);
                self.counted_loop(i, to, |e, next, end| _ = e.around(next, end, b));
                self.facts = always;
                self.facts.keep_rows(rows)
            }
            Act::Each(v, list, from, b) => self.each(*v, list, from, b),
            Act::Rows(v, path, b) => self.rows(*v, path.as_ref(), b),
            Act::Return(x) => self.give_answer(x),
            Act::Break | Act::Continue => {
                let around = self.loops.last().expect("in a loop");
                let (to, live) = (
                    if matches!(act, Act::Break) {
                        around.end
                    } else {
                        around.next
                    },
                    around.live,
                );
                self.drop_to(live);
                self.go(to);
                self.closed();
                if matches!(act, Act::Break)
                    && let Some(around) = self.loops.last_mut()
                {
                    around.broken = true
                }
            }
        }
    }
    fn give_answer(&mut self, x: &'e Node) {
        // Numbers of a loop always go through memory.
        let there = self.frame.is_some() || counted(&self.unit.result);
        if there && counted(&x.ty) {
            let out = Spot::At(self.out.expect("a place for the answer"), 0);
            if let Kind::Take(place) = &x.kind
                && let Kind::Var(v) = place.kind
                && let Spot::Cell(c) = self.variable(v)
            {
                // The variable ends here, so its value just goes on.
                let words = self.words(Spot::Cell(c), &x.ty);
                self.write(words, out);
                self.gone = Some(c)
            } else {
                self.into(x, out)
            }
            if self.open {
                self.answer(Got::Placed, &x.ty)
            }
            self.gone = None
        } else {
            let got = self.eval(x, None);
            if self.open {
                self.answer(got, &x.ty)
            }
        }
    }
    /// Gets ready for the rounds of a loop. What is known then is true before each of them, and
    /// is given together with the number of arrays that were known before.
    fn rounds(
        &mut self,
        v: Option<usize>,
        condition: Option<&'e Node>,
        b: &'e [Step],
    ) -> (usize, Facts<'e>) {
        let news = self.facts.repeat(b);
        let rows = self.facts.rows().len();
        self.look_ahead(&news, v, condition, b);
        (rows, self.facts.clone())
    }
    /// The body of a loop. Says whether some round ends the loop.
    fn around(&mut self, next: Block, end: Block, steps: &'e [Step]) -> bool {
        self.loops.push(Around {
            next,
            end,
            live: self.live,
            broken: false,
        });
        self.scope(steps);
        self.loops.pop().is_some_and(|l| l.broken)
    }
    /// Counts a register up to a number, with the test at the end of each round.
    fn counted_loop(&mut self, i: Variable, to: V, body: impl FnOnce(&mut Self, Block, Block)) {
        let (round, next, end) = (self.block(), self.block(), self.block());
        let from = self.b.use_var(i);
        let any = self.b.ins().icmp(IntCC::SignedLessThan, from, to);
        self.b.ins().brif(any, round, &[], end, &[]);
        self.enter(round);
        body(self, next, end);
        self.leave(next);
        self.enter(next);
        self.open = true;
        let x = self.b.use_var(i);
        // Cannot pass i64::MAX, because it is below the end.
        let x = self.b.ins().iadd_imm_s(x, 1);
        self.b.def_var(i, x);
        let more = self.b.ins().icmp(IntCC::SignedLessThan, x, to);
        self.b.ins().brif(more, round, &[], end, &[]);
        self.enter(end)
    }
    fn each(&mut self, v: usize, list: &'e Node, from: &'e Node, b: &'e [Step]) {
        let outer = self.mark();
        // The array stays as it is during the loop, also when the variable changes.
        let c = self.row([list].into_iter());
        let elem = match &list.ty {
            Ty::List(t) => (**t).clone(),
            _ => Ty::Never,
        };
        if elem == Ty::Never || !self.open {
            return self.clear(outer);
        }
        let list = Spot::Cell(c);
        let from = self.number(from);
        let at = self.shared.layout;
        let p = self.word(list);
        let how = self.b.ins().uload8(I64, FLAGS, p, at.stored);
        let len = self.b.ins().load(I64, FLAGS, p, at.len);
        let data = self.b.ins().load(I64, FLAGS, p, at.data);
        let plain = (elem != Ty::Any).then(|| self.readable(how, &elem));
        let i = self.b.declare_var(I64);
        self.b.def_var(i, from);
        let (rows, always) = self.rounds(Some(v), None, b);
        self.counted_loop(i, len, |e, next, end| {
            let mark = e.mark();
            let i = e.b.use_var(i);
            let got = match plain {
                Some(plain) => {
                    let slow = |e: &mut Self, out| e.element_outside(list, i, out);
                    e.element_of(plain, data, i, &elem, slow)
                }
                None => {
                    let part = e.loose_element([how, data, i], None, list);
                    Got::Lent(Spot::At(part.at, 0))
                }
            };
            e.homes[v] = match got {
                Got::Number(x) => {
                    let var = e.b.declare_var(register(&elem).unwrap_or(I64));
                    e.b.def_var(var, x);
                    Home::Number(var)
                }
                Got::Lent(s) => {
                    let var = e.b.declare_var(I64);
                    let x = e.address(s);
                    e.b.def_var(var, x);
                    Home::Lent(var)
                }
                _ => Home::Nothing,
            };
            e.view(v);
            e.around(next, end, b);
            e.clear(mark)
        });
        self.facts = always;
        self.facts.keep_rows(rows);
        self.clear(outer)
    }
    fn rows(&mut self, v: usize, path: Option<&'e Node>, b: &'e [Step]) {
        let outer = self.mark();
        let line = self.line as i64;
        if let Some(path) = path {
            let path = self.value(path);
            let args = [self.ctx(), self.address(path), self.int(line)];
            let ok = self.ask(support::open_rows as *const (), &args);
            self.must(ok);
            self.clear(outer);
            if !self.open {
                return;
            }
        }
        self.keep(What::Rows, None);
        let (round, next, end) = (self.block(), self.block(), self.block());
        let row = self.cell();
        let (rows, always) = self.rounds(Some(v), None, b);
        self.go(next);
        self.enter(next);
        let args = [self.ctx(), self.address(Spot::Cell(row)), self.int(line)];
        let got = self.ask(support::next_row as *const (), &args);
        self.must(got);
        let more = self.b.ins().icmp_imm_u(IntCC::Equal, got, 1);
        self.b.ins().brif(more, round, &[], end, &[]);
        self.enter(round);
        self.loops.push(Around {
            next,
            end,
            live: self.live,
            broken: false,
        });
        let mark = self.mark();
        self.own(row, &Ty::Text.list());
        self.homes[v] = Home::Value(Spot::Cell(row));
        self.view(v);
        self.scope(b);
        self.clear(mark);
        self.loops.pop();
        self.leave(next);
        self.enter(end);
        self.open = true;
        self.facts = always;
        self.facts.keep_rows(rows);
        self.clear(outer)
    }
    fn close_rows(&mut self) {
        let ctx = self.ctx();
        self.outside(support::close_rows as *const (), &[ctx], None);
    }
    /// The place of a variable that is no number.
    fn variable(&mut self, v: usize) -> Spot {
        match self.homes[v] {
            Home::Value(s) => s,
            _ => unreachable!("{:?} is in no cell", self.unit.vars[v]),
        }
    }
    fn new_variable(&mut self, v: usize, x: &'e Node) {
        let Var { ty, .. } = &self.unit.vars[v];
        let ty = ty.clone();
        if let Some(r) = register(&ty) {
            let mark = self.mark();
            let limits = self.facts.limits(x);
            let x = self.number(x);
            let var = self.b.declare_var(r);
            if self.open {
                self.b.def_var(var, x)
            }
            self.homes[v] = Home::Number(var);
            self.facts.set(v, limits);
            return self.clear(mark);
        }
        if !counted(&ty) {
            let mark = self.mark();
            self.eval(x, None);
            return self.clear(mark);
        }
        let c = self.cell();
        let mark = self.mark();
        self.into(x, Spot::Cell(c));
        self.clear(mark);
        self.own(c, &ty);
        self.homes[v] = Home::Value(Spot::Cell(c));
        self.view(v)
    }
    /// Adds a value of its own, given its words, to an array with elements of this type, and
    /// the variable that has the array.
    fn push(&mut self, to: Spot, elem: &Ty, words: [V; 2], var: Option<usize>) {
        let at = self.shared.layout;
        let (fast, slow, done) = (self.block(), self.cold(), self.block());
        let (p, len) = if let Some([data, len]) = self.push_seen(var, fast, slow) {
            self.put_element(data, len, words, elem);
            (self.word(to), len)
        } else {
            let p = self.word(to);
            let owners = self.b.ins().load(I64, FLAGS, p, 0);
            let how = self.b.ins().uload8(I64, FLAGS, p, at.stored);
            let len = self.b.ins().load(I64, FLAGS, p, at.len);
            let room = self.b.ins().load(I64, FLAGS, p, at.room);
            let alone = self.b.ins().icmp_imm_u(IntCC::Equal, owners, 1);
            let fits = self.b.ins().icmp(IntCC::UnsignedLessThan, len, room);
            let good = self.b.ins().band(alone, fits);
            let good = self.if_plain(good, how, elem);
            self.b.ins().brif(good, fast, &[], slow, &[]);
            self.enter(fast);
            let data = self.b.ins().load(I64, FLAGS, p, at.data);
            if *elem == Ty::Any {
                self.put_loose([how, data, len], words, None, slow)
            } else {
                self.put_element(data, len, words, elem)
            }
            (p, len)
        };
        let len = self.b.ins().iadd_imm_s(len, 1);
        self.b.ins().store(FLAGS, len, p, at.len);
        self.longer(var, len);
        self.go(done);
        self.enter(slow);
        let c = Spot::Cell(self.cell());
        self.write(words, c);
        let args = [to, c].map(|s| self.address(s));
        self.outside(support::push as *const (), &args, None);
        self.look_again(var);
        self.go(done);
        self.enter(done)
    }
    /// Also whether an array stores its elements as it does most likely. Any values may be
    /// stored in several ways.
    fn if_plain(&mut self, good: V, how: V, elem: &Ty) -> V {
        if *elem == Ty::Any {
            return good;
        }
        let plain = self.b.ins().icmp_imm_u(IntCC::Equal, how, storage(elem));
        self.b.ins().band(good, plain)
    }
    /// Puts a value in place of an element, which ends. The cell has it for that long.
    fn replace(&mut self, data: V, i: V, words: [V; 2], elem: &Ty, c: usize) {
        if !counted(elem) {
            return self.put_element(data, i, words, elem);
        }
        let far = self.b.ins().ishl_imm_u(i, 4);
        let from = Spot::At(self.b.ins().iadd(data, far), 0);
        let old = self.words(from, elem);
        self.write(words, from);
        self.write(old, Spot::Cell(c));
        self.drop_value(Spot::Cell(c), elem)
    }
    fn put_element(&mut self, data: V, i: V, [kind, x]: [V; 2], elem: &Ty) {
        let to = self.place(data, i, elem);
        match storage(elem) {
            stored::MIXED => self.write([kind, x], Spot::At(to, 0)),
            stored::BOOL => _ = self.b.ins().istore8(FLAGS, x, to, 0),
            _ => _ = self.b.ins().store(FLAGS, x, to, 0),
        }
    }
    /// Puts a value of its own, given its words and type, in place of an element. `var` is the
    /// variable that has the array.
    fn set_at(
        &mut self,
        to: Spot,
        elem: &Ty,
        i: V,
        (words, ty): ([V; 2], &Ty),
        var: Option<usize>,
    ) {
        let (fast, slow, done) = (self.block(), self.cold(), self.block());
        // Also holds the old element while it ends.
        let c = self.cell();
        let (how, data) = if let Some(data) = self.change_seen(var, i, fast, slow) {
            (data, data)
        } else {
            let at = self.shared.layout;
            let p = self.word(to);
            let owners = self.b.ins().load(I64, FLAGS, p, 0);
            let how = self.b.ins().uload8(I64, FLAGS, p, at.stored);
            let len = self.b.ins().load(I64, FLAGS, p, at.len);
            let alone = self.b.ins().icmp_imm_u(IntCC::Equal, owners, 1);
            let inside = self.b.ins().icmp(IntCC::UnsignedLessThan, i, len);
            let good = self.b.ins().band(alone, inside);
            let good = self.if_plain(good, how, elem);
            self.b.ins().brif(good, fast, &[], slow, &[]);
            self.enter(fast);
            (how, self.b.ins().load(I64, FLAGS, p, at.data))
        };
        if *elem == Ty::Any {
            self.put_loose([how, data, i], words, Some(c), slow)
        } else {
            self.replace(data, i, words, elem, c)
        }
        self.go(done);
        self.enter(slow);
        self.write(words, Spot::Cell(c));
        let has_owner = counted(ty);
        if has_owner {
            self.own(c, ty)
        }
        let line = self.int(self.line as i64);
        let args = [
            self.ctx(),
            self.address(to),
            i,
            self.address(Spot::Cell(c)),
            line,
        ];
        let ok = self.ask(support::set as *const (), &args);
        self.must(ok);
        if has_owner {
            self.disown(c)
        }
        self.look_again(var);
        self.go(done);
        self.enter(done)
    }
}
