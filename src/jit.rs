// Machine code for hot number loops and self-recursive Int functions. The interpreter
// stays the reference: compiled code only reports "this failed", and the interpreter then
// runs the work again to produce the error. All use of Cranelift, and of the memory it
// fills, is in this file.
use super::*;
use std::{
    cell::{Cell, RefCell},
    sync::OnceLock,
};
/// (start, end, registers) -> DONE, FAILED or STOPPED.
pub type LoopCode = unsafe extern "C" fn(i64, i64, *mut i64) -> i32;
/// (argument, depth, result) -> 0 on success.
pub type CallCode = unsafe extern "C" fn(i64, i64, *mut i64) -> i32;

const DONE: i32 = 0;
const FAILED: i32 = 1;
const STOPPED: i32 = 2;

// Interpreting this many operations takes about as long as the first compilation.
const HOT_OPERATIONS: u64 = 400_000;
const HOT_CALLS: u64 = 40_000;
const MOST_LOOPS: usize = 256;

/// One `for` statement: the plan from its last run, and how hot it is.
pub struct Site {
    _name: Rc<str>,
    pub plan: ir::Plan,
    code: Cell<Code<LoopCode>>,
    registers: RefCell<Vec<i64>>,
}
/// What a `for` statement was found to be. Holding the name keeps its address from being
/// reused, so the address identifies the statement.
#[derive(Clone)]
pub enum Known {
    Site(Rc<Site>),
    /// Does more than arithmetic, whatever the types are.
    Other(#[expect(dead_code)] Rc<str>),
}
impl Site {
    /// None: not compiled. Some(None): the machine code met an error and changed nothing,
    /// so the loop must run normally to report it.
    pub fn run(
        &self,
        vm: &mut Vm,
        range: &std::ops::Range<i64>,
        source: Option<&Buffer>,
    ) -> Option<Option<ir::End>> {
        if let Code::Cold(work) = self.code.get() {
            let rounds = range.end.saturating_sub(range.start).max(0) as u64;
            let work = work.saturating_add(rounds.saturating_mul(self.plan.ops.len() as u64));
            self.code
                .set(vm.jit.borrow_mut().loop_code(&self.plan, work))
        }
        let Code::Ready(code) = self.code.get() else {
            return None;
        };
        let mut registers = self.registers.borrow_mut();
        for (n, r) in &self.plan.captures {
            registers[*r] = match vm.read(n)?.0 {
                Value::Int(x) => x,
                Value::F64(x) => x.to_bits() as i64,
                _ => return None,
            }
        }
        let mut at = self.plan.slots.len();
        self.plan.views(vm, source, |x| {
            registers[at] = x;
            at += 1
        })?;
        // SAFETY: the code was made for this plan, whose slots and arrays `registers` has
        // room for, and the engine that owns it lives as long as the Vm. The arrays cannot
        // move while it runs, and it checks every index.
        let end = match unsafe { code(range.start, range.end, registers.as_mut_ptr()) } {
            DONE => ir::End::Rounds,
            STOPPED => ir::End::Stopped,
            _ => return Some(None),
        };
        for (n, r) in &self.plan.captures {
            if self.plan.writes.contains(r) {
                vm.lookup(n).ok()?.0 = match self.plan.slots[*r].kind {
                    ir::Kind::Int => Value::Int(registers[*r]),
                    ir::Kind::Float => Value::F64(f64::from_bits(registers[*r] as u64)),
                }
            }
        }
        Some(Some(end))
    }
}

impl Vm {
    /// Runs a loop of plain arithmetic: as machine code when hot, else by the interpreters
    /// made for it. False: nothing has changed, run it one statement at a time.
    // Out of line, because growing the main interpreter function slows every program.
    #[inline(never)]
    pub fn fast_loop(
        &mut self,
        input: &Rc<str>,
        range: &std::ops::Range<i64>,
        over: ir::Over,
        body: &Block,
    ) -> R<bool> {
        // It takes the input for the counter, so it is only for ranges.
        let integers = |vm: &mut Self| {
            Ok::<_, String>(
                matches!(over, ir::Over::Range) && vm.integer_loop(input, range.clone(), body)?,
            )
        };
        if self.jit.borrow().off() {
            return Ok(integers(self)? || self.numeric_loop(input, range.clone(), over, body));
        }
        let site = self.site(input, range, over, body);
        if let Some(done) = site.as_ref().and_then(|s| s.run(self, range, over.array())) {
            return Ok(done.is_some());
        }
        Ok(integers(self)?
            || site.is_some_and(|s| s.plan.execute(self, range.clone(), over.array()).is_some()))
    }
    /// Runs the rest of a `while` loop of plain arithmetic. False: the loop has not ended,
    /// so go on one statement at a time.
    #[inline(never)]
    pub fn fast_while(&mut self, id: &Rc<str>, condition: &Expr, body: &Block) -> bool {
        // All state is in outer variables, so the loop can move between interpreter and
        // machine code after any round. Working in parts limits what an error repeats.
        const MOST: i64 = 1 << 16;
        let over = ir::Over::While(condition);
        let mut rounds = 64;
        let Some(site) = self.site(id, &(0..rounds), over, body) else {
            return false;
        };
        loop {
            let part = 0..rounds;
            let end = match site.run(self, &part, None) {
                Some(end) => end,
                None => site.plan.execute(self, part, None),
            };
            match end {
                Some(ir::End::Stopped) => return true,
                Some(ir::End::Rounds) => rounds = (rounds * 4).min(MOST),
                None => return false,
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Auto,
    Off,
    Always,
}
fn parse(value: Option<&str>) -> R<Mode> {
    match value {
        None => Ok(Mode::Auto),
        Some("off") => Ok(Mode::Off),
        Some("always") => Ok(Mode::Always),
        Some(x) => Err(format!(
            "TAI_JIT is '{x}', use off or always, or leave it unset"
        )),
    }
}
fn setting() -> &'static R<Mode> {
    static MODE: OnceLock<R<Mode>> = OnceLock::new();
    MODE.get_or_init(|| {
        let value = std::env::var_os("TAI_JIT");
        parse(value.map(|s| s.to_string_lossy().into_owned()).as_deref())
    })
}
/// Reports a mistyped TAI_JIT once, before anything runs.
pub fn check() -> R<()> {
    setting().clone().map(|_| ())
}

#[derive(Clone, Copy)]
pub enum Code<F> {
    /// Work seen so far.
    Cold(u64),
    Ready(F),
    Never,
}
#[derive(Default)]
enum State {
    #[default]
    Untried,
    Ready(Box<engine::Engine>),
    Unavailable,
}
pub struct Jit {
    mode: Mode,
    engine: State,
    loops: HashMap<Vec<u64>, Code<LoopCode>>,
    sites: HashMap<usize, Known>,
    #[cfg(test)]
    pub compiled: usize,
}
impl Default for Jit {
    fn default() -> Self {
        Self::new(setting().clone().unwrap_or(Mode::Off))
    }
}
impl Jit {
    fn new(mode: Mode) -> Self {
        Self {
            mode,
            engine: State::Untried,
            loops: HashMap::new(),
            sites: HashMap::new(),
            #[cfg(test)]
            compiled: 0,
        }
    }
    pub fn off(&self) -> bool {
        self.mode == Mode::Off || matches!(self.engine, State::Unavailable)
    }
    fn hot(&self, work: u64, limit: u64) -> bool {
        self.mode == Mode::Always || work >= limit
    }
    fn compile<F>(&mut self, make: impl FnOnce(&mut engine::Engine) -> Option<F>) -> Code<F> {
        if let State::Untried = self.engine {
            self.engine =
                engine::Engine::new().map_or(State::Unavailable, |e| State::Ready(Box::new(e)))
        }
        let State::Ready(engine) = &mut self.engine else {
            return Code::Never;
        };
        let code = make(engine).map_or(Code::Never, Code::Ready);
        #[cfg(test)]
        {
            self.compiled += 1
        }
        code
    }
    pub fn known(&self, name: &Rc<str>) -> Option<Known> {
        self.sites
            .get(&(Rc::as_ptr(name) as *const u8 as usize))
            .cloned()
    }
    pub fn remember(&mut self, name: &Rc<str>, plan: ir::Plan) -> Rc<Site> {
        let site = Rc::new(Site {
            _name: name.clone(),
            registers: RefCell::new(vec![0; plan.slots.len() + 2 * plan.arrays.len()]),
            code: Cell::new(Code::Cold(0)),
            plan,
        });
        self.note(name, Known::Site(site.clone()));
        site
    }
    pub fn skip(&mut self, name: &Rc<str>) {
        self.note(name, Known::Other(name.clone()))
    }
    fn note(&mut self, name: &Rc<str>, known: Known) {
        let at = Rc::as_ptr(name) as *const u8 as usize;
        if self.sites.len() < MOST_LOOPS || self.sites.contains_key(&at) {
            self.sites.insert(at, known);
        }
    }
    fn loop_code(&mut self, plan: &ir::Plan, work: u64) -> Code<LoopCode> {
        if self.off() {
            return Code::Never;
        }
        if !self.hot(work, HOT_OPERATIONS) {
            return Code::Cold(work);
        }
        // The key is the whole plan, so a loop whose variables change type is another loop.
        let key = plan.key();
        if let Some(code) = self.loops.get(&key) {
            return *code;
        }
        if self.loops.len() >= MOST_LOOPS {
            return Code::Never;
        }
        let code = self.compile(|e| e.number_loop(plan));
        self.loops.insert(key, code);
        code
    }
    /// What to use for the next call after one more interpreted call.
    pub fn call_code(&mut self, f: &fast::Pure, calls: u64) -> Code<CallCode> {
        if self.off() {
            Code::Never
        } else if self.hot(calls, HOT_CALLS) {
            self.compile(|e| e.function(f))
        } else {
            Code::Cold(calls + 1)
        }
    }
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
mod engine {
    use super::*;
    pub enum Engine {}
    impl Engine {
        pub fn new() -> Option<Self> {
            None
        }
        pub fn number_loop(&mut self, _: &ir::Plan) -> Option<LoopCode> {
            match *self {}
        }
        pub fn function(&mut self, _: &fast::Pure) -> Option<CallCode> {
            match *self {}
        }
    }
}
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
mod engine {
    use super::*;
    use crate::ir::{Init, Inst, Kind, Number, Op, Test};
    use cranelift_codegen::{
        Context,
        ir::{
            AbiParam, Block, FuncRef, InstBuilder, MemFlagsData, Signature, Value as V,
            condcodes::{FloatCC, IntCC},
            types::{F64, I32, I64},
        },
        isa::CallConv,
        settings::{self, Configurable},
    };
    use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
    use cranelift_jit::{JITBuilder, JITModule};
    use cranelift_module::{FuncId, Linkage, Module};

    // The same `%` as the interpreter: neither CPU has an instruction for it.
    extern "C" fn remainder(a: f64, b: f64) -> f64 {
        a % b
    }
    // Where the code goes on a Mac. Signed programs may run new code only from memory made
    // with MAP_JIT, and need the entitlement com.apple.security.cs.allow-jit. Without it
    // the system refuses this memory, but with ordinary memory it would end the program.
    #[cfg(target_os = "macos")]
    mod memory {
        use cranelift_jit::{BranchProtection, JITMemoryKind, JITMemoryProvider};
        use cranelift_module::ModuleResult;
        use std::io;
        // Address space only. Pages take real memory when written.
        const SIZE: usize = 16 << 20;
        pub struct Memory {
            // An address, because a pointer is not Send. Zero after release.
            start: usize,
            used: usize,
        }
        impl Memory {
            pub fn reserve() -> Option<Box<dyn JITMemoryProvider + Send>> {
                let all = libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC;
                let kind = libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_JIT;
                // SAFETY: a new private mapping.
                let at = unsafe { libc::mmap(std::ptr::null_mut(), SIZE, all, kind, -1, 0) };
                (at != libc::MAP_FAILED).then(|| {
                    Box::new(Self {
                        start: at as usize,
                        used: 0,
                    }) as _
                })
            }
        }
        impl JITMemoryProvider for Memory {
            fn allocate(
                &mut self,
                size: usize,
                align: u64,
                _: JITMemoryKind,
            ) -> io::Result<*mut u8> {
                let from = self.used.next_multiple_of(align as usize);
                if self.start == 0 || size > SIZE - from.min(SIZE) {
                    return Err(io::ErrorKind::OutOfMemory.into());
                }
                self.used = from + size;
                Ok((self.start + from) as *mut u8)
            }
            unsafe fn free_memory(&mut self) {
                if self.start != 0 {
                    // SAFETY: this is the whole mapping made by `reserve`. The caller promises
                    // that no code in it will run.
                    unsafe { libc::munmap(self.start as *mut _, SIZE) };
                    self.start = 0
                }
            }
            fn finalize(&mut self, _: BranchProtection) -> ModuleResult<()> {
                unsafe extern "C" {
                    fn sys_icache_invalidate(start: *mut std::ffi::c_void, size: usize);
                }
                // SAFETY: the range is mapped.
                unsafe { sys_icache_invalidate(self.start as *mut _, self.used) };
                Ok(())
            }
        }
        /// While this lives, the thread may write code memory but not run it.
        /// Intel has no such switch.
        pub struct Writing;
        impl Writing {
            pub fn start() -> Self {
                #[cfg(target_arch = "aarch64")]
                // SAFETY: no compiled code runs on this thread before the switch back.
                unsafe {
                    libc::pthread_jit_write_protect_np(0)
                };
                Self
            }
        }
        impl Drop for Writing {
            fn drop(&mut self) {
                #[cfg(target_arch = "aarch64")]
                // SAFETY: writing ended.
                unsafe {
                    libc::pthread_jit_write_protect_np(1)
                }
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    mod memory {
        pub struct Writing;
        impl Writing {
            pub fn start() -> Self {
                Self
            }
        }
    }
    // Cranelift panics if memory cannot be made executable, and a release build ends on a
    // panic. Try the same steps on one page first.
    #[cfg(all(unix, not(target_os = "macos")))]
    fn executable_memory() -> bool {
        // SAFETY: a private page that nothing else refers to, released before returning.
        unsafe {
            let size = libc::sysconf(libc::_SC_PAGESIZE) as usize;
            let write = libc::PROT_READ | libc::PROT_WRITE;
            let private = libc::MAP_PRIVATE | libc::MAP_ANON;
            let page = libc::mmap(std::ptr::null_mut(), size, write, private, -1, 0);
            if page == libc::MAP_FAILED {
                return false;
            }
            let ok = libc::mprotect(page, size, libc::PROT_READ | libc::PROT_EXEC) == 0;
            libc::munmap(page, size);
            ok
        }
    }
    #[cfg(windows)]
    fn executable_memory() -> bool {
        use std::ffi::c_void;
        unsafe extern "system" {
            fn VirtualAlloc(at: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
            fn VirtualProtect(at: *mut c_void, size: usize, new: u32, old: *mut u32) -> i32;
            fn VirtualFree(at: *mut c_void, size: usize, kind: u32) -> i32;
        }
        const COMMIT_RESERVE: u32 = 0x3000;
        const RELEASE: u32 = 0x8000;
        const READ_WRITE: u32 = 0x04;
        const EXECUTE_READ: u32 = 0x20;
        // SAFETY: a private page that nothing else refers to, released before returning.
        unsafe {
            let page = VirtualAlloc(std::ptr::null_mut(), 4096, COMMIT_RESERVE, READ_WRITE);
            if page.is_null() {
                return false;
            }
            let mut old = 0;
            let ok = VirtualProtect(page, 4096, EXECUTE_READ, &mut old) != 0;
            VirtualFree(page, 0, RELEASE);
            ok
        }
    }

    pub struct Engine {
        // Always present. Taken only by drop.
        module: Option<JITModule>,
        context: Context,
        builder: FunctionBuilderContext,
        count: usize,
    }
    impl Drop for Engine {
        fn drop(&mut self) {
            if let Some(module) = self.module.take() {
                // SAFETY: every pointer into this memory lives in the same Vm, which is
                // being dropped, so no compiled code can run again.
                unsafe { module.free_memory() }
            }
        }
    }
    impl Engine {
        pub fn new() -> Option<Self> {
            #[cfg(not(target_os = "macos"))]
            if !executable_memory() {
                return None;
            }
            let mut flags = settings::builder();
            flags.set("opt_level", "speed").ok()?;
            let isa = cranelift_native::builder()
                .ok()?
                .finish(settings::Flags::new(flags))
                .ok()?;
            let names = cranelift_module::default_libcall_names();
            #[cfg_attr(not(target_os = "macos"), expect(unused_mut))]
            let mut builder = JITBuilder::with_isa(isa, names);
            #[cfg(target_os = "macos")]
            builder.memory_provider(memory::Memory::reserve()?);
            let module = JITModule::new(builder);
            Some(Self {
                context: module.make_context(),
                module: Some(module),
                builder: FunctionBuilderContext::new(),
                count: 0,
            })
        }
        // Declares a function and fills its body. Not runnable before `finish`.
        fn define(
            &mut self,
            sig: Signature,
            body: impl FnOnce(&mut Body, &mut JITModule, FuncId),
        ) -> Option<FuncId> {
            let module = self.module.as_mut()?;
            self.count += 1;
            let name = format!("tai{}", self.count);
            let id = module.declare_function(&name, Linkage::Local, &sig).ok()?;
            self.context.func.signature = sig;
            let mut b = FunctionBuilder::new(&mut self.context.func, &mut self.builder);
            let entry = b.create_block();
            b.append_block_params_for_function_params(entry);
            b.switch_to_block(entry);
            let failed = b.create_block();
            b.set_cold_block(failed);
            let mut body_builder = Body { b, entry, failed };
            body(&mut body_builder, module, id);
            let mut b = body_builder.b;
            b.seal_all_blocks();
            b.finalize(module.target_config());
            let done = module.define_function(id, &mut self.context);
            module.clear_context(&mut self.context);
            done.ok()?;
            Some(id)
        }
        fn finish(&mut self, id: FuncId) -> Option<*const u8> {
            let module = self.module.as_mut()?;
            module.finalize_definitions().ok()?;
            Some(module.get_finalized_function(id))
        }
        // Three words in, a status out: the shape of LoopCode and CallCode.
        fn entry_signature(&self) -> Option<Signature> {
            let mut sig = self.module.as_ref()?.make_signature();
            sig.params = vec![AbiParam::new(I64); 3];
            sig.returns = vec![AbiParam::new(I32)];
            Some(sig)
        }
        pub fn number_loop(&mut self, plan: &ir::Plan) -> Option<LoopCode> {
            let _writing = memory::Writing::start();
            let sig = self.entry_signature()?;
            let mut float = sig.clone();
            float.params = vec![AbiParam::new(F64); 2];
            float.returns = vec![AbiParam::new(F64)];
            let id = self.define(sig, |body, _, _| {
                let [start, end, registers] = body.params();
                let ty = |k: Kind| if k == Kind::Int { I64 } else { F64 };
                let vars: Vec<_> = plan
                    .slots
                    .iter()
                    .map(|s| body.b.declare_var(ty(s.kind)))
                    .collect();
                for (slot, &var) in plan.slots.iter().zip(&vars) {
                    if let Init::Constant(x) = slot.init {
                        let x = match x {
                            Number::I(x) => body.int(x),
                            Number::F(x) => body.b.ins().f64const(x),
                        };
                        body.b.def_var(var, x)
                    }
                }
                let at = |r: usize| i32::try_from(r * 8).unwrap_or(i32::MAX);
                let flags = MemFlagsData::trusted();
                for &(_, r) in &plan.captures {
                    let x = body
                        .b
                        .ins()
                        .load(ty(plan.slots[r].kind), flags, registers, at(r));
                    body.b.def_var(vars[r], x)
                }
                let arrays: Vec<[V; 2]> = (0..plan.arrays.len())
                    .map(|a| {
                        [0, 1].map(|part| {
                            let from = at(plan.slots.len() + 2 * a + part);
                            body.b.ins().load(I64, flags, registers, from)
                        })
                    })
                    .collect();
                body.b.def_var(vars[0], start);
                // Test at the end of each round, so a round has one jump.
                let (round, done) = (body.block(), body.block());
                let any = body.b.ins().icmp(IntCC::SignedLessThan, start, end);
                body.b.ins().brif(any, round, &[], done, &[]);
                body.b.switch_to_block(round);
                // Every place that a jump goes to starts a block. The last one, after all
                // instructions, moves on to the next round.
                let mut starts = vec![None; plan.ops.len() + 1];
                for op in &plan.ops {
                    if let Inst::Jump(to) | Inst::Branch { to, .. } = *op {
                        starts[to].get_or_insert_with(|| body.block());
                    }
                }
                // False after a jump, where nothing falls through.
                let mut open = true;
                let mut stopped = None;
                for (&op, start) in plan.ops.iter().zip(&starts) {
                    if let Some(start) = *start {
                        if open {
                            body.b.ins().jump(start, &[]);
                        }
                        body.b.switch_to_block(start);
                        open = true
                    }
                    if !open {
                        // Code after break or continue in the same block.
                        continue;
                    }
                    match op {
                        Inst::Copy(d, x) => {
                            let x = body.b.use_var(vars[x]);
                            body.b.def_var(vars[d], x)
                        }
                        Inst::Calc(d, op, x, y) => {
                            let constant = match plan.slots[y].init {
                                Init::Constant(Number::I(c)) => Some(c),
                                _ => None,
                            };
                            let (x, y) = (body.b.use_var(vars[x]), body.b.use_var(vars[y]));
                            let x = match plan.slots[d].kind {
                                Kind::Int => body.integer(op, x, y, constant),
                                Kind::Float => body.real(op, x, y, &float),
                            };
                            body.b.def_var(vars[d], x)
                        }
                        Inst::Branch {
                            test,
                            a,
                            b,
                            when,
                            to,
                        } => {
                            let kind = plan.slots[a].kind;
                            let (a, b) = (body.b.use_var(vars[a]), body.b.use_var(vars[b]));
                            let yes = body.compare(kind, test, a, b);
                            let other = body.block();
                            let to = starts[to].unwrap_or(other);
                            let (then, or) = if when { (to, other) } else { (other, to) };
                            body.b.ins().brif(yes, then, &[], or, &[]);
                            body.b.switch_to_block(other)
                        }
                        Inst::Load(d, a, i) => {
                            let [data, len] = arrays[a];
                            let i = body.b.use_var(vars[i]);
                            // Unsigned, so a negative index is outside too.
                            let outside =
                                body.b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, i, len);
                            body.fail_if(outside);
                            let offset = body.b.ins().ishl_imm_u(i, 3);
                            let from = body.b.ins().iadd(data, offset);
                            let x = body.b.ins().load(ty(plan.slots[d].kind), flags, from, 0);
                            body.b.def_var(vars[d], x)
                        }
                        Inst::Length(d, a) => body.b.def_var(vars[d], arrays[a][1]),
                        Inst::Jump(to) => {
                            if let Some(to) = starts[to] {
                                body.b.ins().jump(to, &[]);
                            }
                            open = false
                        }
                        Inst::Stop => {
                            let to = *stopped.get_or_insert_with(|| body.block());
                            body.b.ins().jump(to, &[]);
                            open = false
                        }
                    }
                }
                let next = starts[plan.ops.len()].unwrap_or_else(|| body.block());
                if open {
                    body.b.ins().jump(next, &[]);
                }
                body.b.switch_to_block(next);
                let i = body.b.use_var(vars[0]);
                // Cannot pass i64::MAX, because i is below `end`.
                let i = body.b.ins().iadd_imm_s(i, 1);
                body.b.def_var(vars[0], i);
                let more = body.b.ins().icmp(IntCC::SignedLessThan, i, end);
                body.b.ins().brif(more, round, &[], done, &[]);
                let ends = [(Some(done), DONE), (stopped, STOPPED)];
                for (block, status) in ends {
                    let Some(block) = block else { continue };
                    body.b.switch_to_block(block);
                    for &r in &plan.writes {
                        let x = body.b.use_var(vars[r]);
                        body.b.ins().store(flags, x, registers, at(r));
                    }
                    body.status(status)
                }
                body.b.switch_to_block(body.failed);
                body.status(FAILED)
            })?;
            let code = self.finish(id)?;
            // SAFETY: the function was built with entry_signature, which matches LoopCode.
            Some(unsafe { std::mem::transmute::<*const u8, LoopCode>(code) })
        }
        pub fn function(&mut self, f: &fast::Pure) -> Option<CallCode> {
            let _writing = memory::Writing::start();
            // Calls itself with two results in registers. That is not a C signature, so
            // a small entry function wraps it.
            let mut sig = Signature::new(CallConv::Tail);
            sig.params = vec![AbiParam::new(I64); 2];
            sig.returns = vec![AbiParam::new(I64), AbiParam::new(I32)];
            let inner = self.define(sig, |body, module, id| {
                let own = module.declare_func_in_func(id, body.b.func);
                let [x, depth] = body.params();
                let deep =
                    body.b
                        .ins()
                        .icmp_imm_s(IntCC::SignedGreaterThan, depth, fast::DEEPEST as i64);
                body.fail_if(deep);
                let me = Own { own, x, depth };
                for (a, b, value) in &f.cases {
                    let (a, b) = (body.node(a, &me), body.node(b, &me));
                    let yes = body.b.ins().icmp(IntCC::SignedLessThanOrEqual, a, b);
                    let (take, next) = (body.block(), body.block());
                    body.b.ins().brif(yes, take, &[], next, &[]);
                    body.b.switch_to_block(take);
                    let v = body.node(value, &me);
                    body.answer(v, 0);
                    body.b.switch_to_block(next);
                }
                let v = body.node(&f.last, &me);
                body.answer(v, 0);
                body.b.switch_to_block(body.failed);
                let zero = body.int(0);
                body.answer(zero, 1)
            })?;
            let sig = self.entry_signature()?;
            let id = self.define(sig, |body, module, _| {
                let inner = module.declare_func_in_func(inner, body.b.func);
                let [x, depth, result] = body.params();
                let call = body.b.ins().call(inner, &[x, depth]);
                let results = body.b.inst_results(call);
                let (v, status) = (results[0], results[1]);
                let flags = MemFlagsData::trusted();
                body.b.ins().store(flags, v, result, 0);
                body.b.ins().return_(&[status]);
                body.b.switch_to_block(body.failed);
                body.status(FAILED)
            })?;
            let code = self.finish(id)?;
            // SAFETY: the function was built with entry_signature, which matches CallCode.
            Some(unsafe { std::mem::transmute::<*const u8, CallCode>(code) })
        }
    }

    struct Own {
        own: FuncRef,
        x: V,
        depth: V,
    }
    struct Body<'a> {
        b: FunctionBuilder<'a>,
        entry: Block,
        failed: Block,
    }
    impl Body<'_> {
        fn params<const N: usize>(&self) -> [V; N] {
            std::array::from_fn(|i| self.b.block_params(self.entry)[i])
        }
        fn block(&mut self) -> Block {
            self.b.create_block()
        }
        fn int(&mut self, x: i64) -> V {
            self.b.ins().iconst(I64, x)
        }
        fn status(&mut self, x: i32) {
            let x = self.b.ins().iconst(I32, i64::from(x));
            self.b.ins().return_(&[x]);
        }
        fn answer(&mut self, v: V, status: i64) {
            let status = self.b.ins().iconst(I32, status);
            self.b.ins().return_(&[v, status]);
        }
        fn fail_if(&mut self, bad: V) {
            let next = self.block();
            self.b.ins().brif(bad, self.failed, &[], next, &[]);
            self.b.switch_to_block(next);
        }
        fn compare(&mut self, kind: Kind, test: Test, a: V, b: V) -> V {
            match kind {
                Kind::Int => {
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
                Kind::Float => {
                    // With NaN all of these are false, except NotEqual.
                    let test = match test {
                        Test::Less => FloatCC::LessThan,
                        Test::LessEqual => FloatCC::LessThanOrEqual,
                        Test::Greater => FloatCC::GreaterThan,
                        Test::GreaterEqual => FloatCC::GreaterThanOrEqual,
                        Test::Equal => FloatCC::Equal,
                        Test::NotEqual => FloatCC::NotEqual,
                    };
                    self.b.ins().fcmp(test, a, b)
                }
            }
        }
        // Checked like i64::checked_*. `constant` is the right side when known.
        fn integer(&mut self, op: Op, x: V, y: V, constant: Option<i64>) -> V {
            let (v, overflow) = match op {
                Op::Add => self.b.ins().sadd_overflow(x, y),
                Op::Sub => self.b.ins().ssub_overflow(x, y),
                Op::Mul => self.b.ins().smul_overflow(x, y),
                Op::Div | Op::Rem => {
                    if constant.is_none_or(|c| c == 0 || c == -1) {
                        let zero = self.b.ins().icmp_imm_s(IntCC::Equal, y, 0);
                        self.fail_if(zero);
                        // i64::MIN / -1 does not fit, and the CPU may stop the program.
                        let least = self.b.ins().icmp_imm_s(IntCC::Equal, x, i64::MIN);
                        let minus = self.b.ins().icmp_imm_s(IntCC::Equal, y, -1);
                        let both = self.b.ins().band(least, minus);
                        self.fail_if(both);
                    }
                    return if let Op::Div = op {
                        self.b.ins().sdiv(x, y)
                    } else {
                        self.b.ins().srem(x, y)
                    };
                }
            };
            self.fail_if(overflow);
            v
        }
        fn real(&mut self, op: Op, x: V, y: V, remainder_signature: &Signature) -> V {
            if let Op::Div | Op::Rem = op {
                // True for -0.0 too, false for NaN.
                let zero = self.b.ins().f64const(0.);
                let zero = self.b.ins().fcmp(FloatCC::Equal, y, zero);
                self.fail_if(zero)
            }
            match op {
                Op::Add => self.b.ins().fadd(x, y),
                Op::Sub => self.b.ins().fsub(x, y),
                Op::Mul => self.b.ins().fmul(x, y),
                Op::Div => self.b.ins().fdiv(x, y),
                Op::Rem => {
                    let sig = self.b.import_signature(remainder_signature.clone());
                    let f = self.int(remainder as extern "C" fn(f64, f64) -> f64 as usize as i64);
                    let call = self.b.ins().call_indirect(sig, f, &[x, y]);
                    self.b.inst_results(call)[0]
                }
            }
        }
        fn node(&mut self, n: &fast::Node, me: &Own) -> V {
            use fast::Node::*;
            match n {
                Const(x) => self.int(*x),
                Input => me.x,
                Binary(op, a, b) => {
                    let constant = match **b {
                        Const(c) => Some(c),
                        _ => None,
                    };
                    let (a, b) = (self.node(a, me), self.node(b, me));
                    self.integer(*op, a, b, constant)
                }
                Call(a) => {
                    let a = self.node(a, me);
                    let depth = self.b.ins().iadd_imm_s(me.depth, 1);
                    let call = self.b.ins().call(me.own, &[a, depth]);
                    let results = self.b.inst_results(call);
                    let (v, status) = (results[0], results[1]);
                    self.fail_if(status);
                    v
                }
                // Pure::compile creates these only for loops, which never get here.
                Acc | Index(..) => {
                    let yes = self.b.ins().iconst(I32, 1);
                    self.fail_if(yes);
                    self.int(0)
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn vm(mode: Mode) -> Vm {
        let vm = Vm::default();
        *vm.jit.borrow_mut() = Jit::new(mode);
        vm
    }
    // Everything a program can observe: its error, then its variables bit by bit.
    fn observe(src: &str, mode: Mode, names: &[&str]) -> (Vec<String>, usize) {
        let mut vm = vm(mode);
        let error = vm.execute(src, false).err().unwrap_or_default();
        let mut out = vec![error];
        for n in names {
            out.push(match vm.read(n).map(|b| &b.0) {
                Some(Value::F64(x)) if x.is_nan() => "NaN".into(),
                Some(Value::F64(x)) => format!("{:x}", x.to_bits()),
                Some(Value::Int(x)) => x.to_string(),
                _ => "none".into(),
            })
        }
        let compiled = vm.jit.borrow().compiled;
        (out, compiled)
    }
    struct Random(u64);
    impl Random {
        fn next(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as usize % n
        }
        fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
            of[self.next(of.len())]
        }
        fn expr(&mut self, leaves: &[&str], deep: usize) -> String {
            if deep == 0 || self.next(4) == 0 {
                return self.pick(leaves).into();
            }
            let op = self.pick(&["+", "-", "*", "/", "%", "+", "-"]);
            format!(
                "({} {op} {})",
                self.expr(leaves, deep - 1),
                self.expr(leaves, deep - 1)
            )
        }
    }
    #[test]
    fn random_loops_match_the_interpreter() {
        let mut r = Random(0x5EED);
        let (mut failed, mut passed) = (0, 0);
        for _ in 0..3000 {
            let ints = [
                "i",
                "a",
                "b",
                "c",
                "1",
                "3",
                "7",
                "1000003",
                "0",
                "9223372036854775807",
                "(0 - 1)",
            ];
            let reals = [
                "x",
                "y",
                "0.5",
                "1.0",
                "3.25",
                "0.0",
                "1e308",
                "(0.0 - 1.0)",
            ];
            let first = [
                "1",
                "7",
                "(0 - 9223372036854775807 - 1)",
                "9223372036854775807",
                "0",
            ];
            let start = r.next(50) as i64 - 25;
            let src = format!(
                "var a = {}\nvar b = {}\nvar c = 5\nvar x = {}\nvar y = 0.0 * (0.0 - 1.0)\nfor i in ({start})..{} {{\n a = {}\n b = {}\n x = {}\n t = {}\n y = t\n c = {} % 1009\n}}",
                r.pick(&first),
                r.pick(&first),
                r.pick(&["2.5", "1e308", "(1e308 * 10.0)"]),
                start + 40 + r.next(60) as i64,
                r.expr(&ints, 1),
                r.expr(&ints, 2),
                r.expr(&reals, 2),
                r.expr(&reals, 2),
                r.expr(&ints, 2)
            );
            let names = ["a", "b", "c", "x", "y"];
            let (slow, none) = observe(&src, Mode::Off, &names);
            let (fast, _) = observe(&src, Mode::Always, &names);
            assert_eq!(slow, fast, "{src}");
            assert_eq!(none, 0);
            if slow[0].is_empty() {
                passed += 1
            } else {
                failed += 1
            }
        }
        assert!(passed > 200 && failed > 200, "{passed} {failed}");
    }
    #[test]
    fn random_functions_match_the_interpreter() {
        let mut r = Random(77);
        let (mut failed, mut passed, mut compiled) = (0, 0, 0);
        for _ in 0..1500 {
            let leaves = ["n", "n", "1", "2", "5", "0", "9223372036854775807"];
            let calls = ["f(n - 1)", "f(n - 2)", "f(n / 2)", "n", "3"];
            let src = format!(
                "fn f(n: Int) -> Int {{\n if n <= {} {{ return {} }}\n return {} + {}\n}}\nz = f({})",
                r.pick(&["1", "2", "0"]),
                r.expr(&leaves, 1),
                r.expr(&calls, 1),
                r.expr(&leaves, 1),
                r.pick(&["9", "0", "14", "127", "128", "129", "(0 - 5)"])
            );
            // Two calls to itself from 127 would never end.
            if src.contains("f(12") && src.matches("f(n").count() > 2 {
                continue;
            }
            let (slow, _) = observe(&src, Mode::Off, &["z"]);
            let (fast, n) = observe(&src, Mode::Always, &["z"]);
            assert_eq!(slow, fast, "{src}");
            compiled += n;
            if slow[0].is_empty() {
                passed += 1
            } else {
                failed += 1
            }
        }
        assert!(
            passed > 200 && failed > 100 && compiled > 500,
            "{passed} {failed} {compiled}"
        );
    }
    fn agree(src: &str, names: &[&str]) -> (Vec<String>, usize) {
        let slow = observe(src, Mode::Off, names).0;
        let (fast, compiled) = observe(src, Mode::Always, names);
        assert_eq!(slow, fast, "{src}");
        (fast, compiled)
    }
    #[test]
    fn errors_keep_their_line_and_earlier_changes() {
        for (bad, message) in [
            ("a = a + 1 / (i - AT)", "division by zero"),
            ("a = a + 1 % (i - AT)", "division by zero"),
            ("a = a + 9223372036854775807 * (i / AT)", "integer overflow"),
            ("t = 1.0 / (x - x)", "division by zero"),
        ] {
            for at in ["1", "50", "99"] {
                let bad = bad.replace("AT", at);
                let src = format!(
                    "var a = 5\nvar x = 1.5\nfor i in 1..100 {{\n x = x * 1.01\n {bad}\n}}"
                );
                let (seen, compiled) = agree(&src, &["a", "x"]);
                assert!(
                    seen[0].contains(message) && seen[0].contains("line 5"),
                    "{seen:?}"
                );
                assert_eq!(compiled, 1);
            }
        }
    }
    #[test]
    fn numbers_at_the_edges() {
        for (start, step) in [
            ("0.0 - 0.0", "x * (0.0 - 1.0)"),
            ("1e308 * 10.0", "x - x"),
            ("1e308 * 10.0", "x % 3.0"),
            ("5e-324", "x / 2.0"),
            ("0.0 - 7.5", "x % 2.0"),
        ] {
            let src =
                format!("var x = {start}\nvar n = 0\nfor i in 0..41 {{ x = {step}; n = n + 1 }}");
            assert_eq!(agree(&src, &["x", "n"]).1, 1, "{src}");
        }
        for step in ["a / b", "a % b", "a - 1", "a * b", "(0 - a) / 1"] {
            let src = format!(
                "var a = 0 - 9223372036854775807 - 1\nvar b = 0 - 1\nfor i in 0..40 {{ a = {step} }}"
            );
            assert!(
                agree(&src, &["a"]).0[0].contains("integer overflow"),
                "{src}"
            );
        }
        // The last round number there is, and no rounds at all.
        for range in [
            "9223372036854775700..9223372036854775807",
            "(0 - 9223372036854775807)..(0 - 9223372036854775700)",
            "40..0",
        ] {
            agree(&format!("var a = 0\nfor i in {range} {{ a = i }}"), &["a"]);
        }
    }
    #[test]
    fn depth_stops_at_the_same_call() {
        let f = "fn f(n: Int) -> Int {\n if n <= 0 { return 0 }\n return f(n - 1) + 1\n}\n";
        let mut limit = None;
        for n in 120..135 {
            let (seen, compiled) = agree(&format!("{f}z = f({n})"), &["z"]);
            assert_eq!(compiled, 1);
            if limit.is_none() && !seen[0].is_empty() {
                assert!(seen[0].contains("call depth exceeded"));
                limit = Some(n)
            }
            // Starting from inside another function leaves less room.
            let outer = format!(
                "{f}fn g(n: Int) -> Int {{\n var r = 0\n r = f(n)\n return r\n}}\nz = g({n})"
            );
            agree(&outer, &["z"]);
        }
        assert!(limit.is_some());
    }
    #[test]
    fn a_nested_loop_is_compiled_once() {
        let src = "var t = 0\nfor k in 0..3000 {\n for i in 0..40 { t = (t + i * k) % 1009 }\n}";
        assert_eq!(agree(src, &["t"]).1, 1);
        // The default waits until the work is worth it.
        let short = src.replace("3000", "300");
        assert_eq!(observe(&short, Mode::Auto, &["t"]).1, 0);
        let long = src.replace("3000", "30000");
        assert_eq!(observe(&long, Mode::Auto, &["t"]).1, 1);
    }
    #[test]
    fn a_loop_may_see_other_types_next_time() {
        let src = "fn f(start, step) {\n var a = start\n for i in 0..50 { a = a * step + step }\n return a\n}\nx = f(1, 1)\ny = f(1.0, 0.5)\nz = f(2, 1)\nw = f(1.5, 0.25)";
        let (seen, compiled) = agree(src, &["x", "y", "z", "w"]);
        assert_eq!((seen[0].as_str(), compiled), ("", 2));
        // A name that is new in one call and already taken in the next.
        let src = "var a = 1\nfn f(b) {\n var r = 0\n if b > 0 { t = 9 }\n for i in 0..40 { t = i + b; r = r + t }\n return r\n}\nx = f(0)\ny = f(3)";
        agree(src, &["x", "y"]);
    }
    #[test]
    fn many_loops_stay_correct_past_the_limit() {
        let mut src = String::from("var t = 1\n");
        for k in 0..MOST_LOOPS + 20 {
            src += &format!("for i in 0..40 {{ t = (t * {} + i) % 1000003 }}\n", k + 2)
        }
        assert_eq!(agree(&src, &["t"]).1, MOST_LOOPS);
    }
    #[test]
    fn works_when_the_system_refuses_code_memory() {
        let src = "fn f(n: Int) -> Int {\n if n <= 1 { return n }\n return f(n - 1) + f(n - 2)\n}\nvar t = 0\nfor i in 0..100 { t = t + i }\nz = f(12)";
        let mut vm = vm(Mode::Always);
        vm.jit.borrow_mut().engine = State::Unavailable;
        vm.execute(src, false).unwrap();
        assert!(vm.read("t").unwrap().0 == Value::Int(4950));
        assert!(vm.read("z").unwrap().0 == Value::Int(144));
        assert_eq!(vm.jit.borrow().compiled, 0);
    }
    #[test]
    fn settings() {
        assert_eq!(parse(None), Ok(Mode::Auto));
        assert_eq!(parse(Some("off")), Ok(Mode::Off));
        assert_eq!(parse(Some("always")), Ok(Mode::Always));
        assert!(parse(Some("on")).is_err() && parse(Some("")).is_err());
    }
    // A lone value is a statement that plans do not accept, so with it the loop runs one
    // statement at a time. That is the behavior the other two must match.
    fn agree_with_statements(src: &str, names: &[&str]) -> (Vec<String>, usize) {
        let plain = src.replace("{ //", "{ 0 //");
        assert_ne!(plain, src, "mark the loop with a comment");
        let slow = observe(&plain, Mode::Off, names).0;
        assert_eq!(slow, observe(src, Mode::Off, names).0, "{src}");
        let (fast, compiled) = observe(src, Mode::Always, names);
        assert_eq!(slow, fast, "{src}");
        (fast, compiled)
    }
    impl Random {
        fn test(&mut self, ints: &[&str], reals: &[&str], deep: usize) -> String {
            match self.next(if deep == 0 { 3 } else { 6 }) {
                0 => {
                    let op = self.pick(&["<", "<=", ">", ">=", "==", "!="]);
                    let right = self.pick(&["0", "x", "1.5", "y"]);
                    format!("{} {op} {right}", self.pick(reals))
                }
                1 | 2 => {
                    let op = self.pick(&["<", "<=", ">", ">=", "==", "!="]);
                    format!("{} {op} {}", self.expr(ints, 1), self.pick(ints))
                }
                3 => format!("!({})", self.test(ints, reals, deep - 1)),
                n => format!(
                    "({}) {} ({})",
                    self.test(ints, reals, deep - 1),
                    if n == 4 { "&&" } else { "||" },
                    self.test(ints, reals, deep - 1)
                ),
            }
        }
        fn body(&mut self, ints: &[&str], reals: &[&str], deep: usize) -> String {
            let mut out = String::new();
            for _ in 0..1 + self.next(3) {
                out += &match self.next(if deep == 0 { 4 } else { 8 }) {
                    0 | 1 => format!("a = {} % 1009\n", self.expr(ints, 1)),
                    2 => format!("b = {} % 97\n", self.expr(ints, 2)),
                    3 => format!("x = {}\n", self.expr(reals, 1)),
                    4 => {
                        let exit = self.pick(&["continue", "continue", "break"]);
                        format!("if {} {{ {exit} }}\n", self.test(ints, reals, 1))
                    }
                    5 => {
                        // The name is free again after the block.
                        let test = self.test(ints, reals, 1);
                        format!("if {test} {{\nt = {}\nb = t\n}}\n", self.expr(ints, 1))
                    }
                    _ => format!(
                        "if {} {{\n{}}} else {{\n{}}}\n",
                        self.test(ints, reals, 2),
                        self.body(ints, reals, deep - 1),
                        self.body(ints, reals, deep - 1)
                    ),
                }
            }
            out
        }
    }
    #[test]
    fn random_branches_match_the_interpreter() {
        let mut r = Random(0xB2A9C4);
        let (mut failed, mut passed, mut compiled) = (0, 0, 0);
        for _ in 0..3000 {
            let ints = ["i", "i", "a", "b", "1", "3", "50", "0", "(0 - 1)"];
            let reals = ["x", "y", "0.5", "2", "1.25", "(0.0 - 1.0)"];
            let src = format!(
                "var a = {}\nvar b = 2\nvar x = {}\nvar y = {}\nfor i in 0..{} {{ //\n{}{}}}",
                r.pick(&["1", "7", "9223372036854775807"]),
                r.pick(&["2.5", "0.0", "1e308"]),
                r.pick(&[
                    "1.5",
                    "0.0 * (0.0 - 1.0)",
                    "(1e308 * 10.0) - (1e308 * 10.0)"
                ]),
                35 + r.next(60),
                r.body(&ints, &reals, 2),
                r.body(&ints, &reals, 1)
            );
            let (seen, n) = agree_with_statements(&src, &["a", "b", "x", "y"]);
            compiled += n;
            if seen[0].is_empty() {
                passed += 1
            } else {
                failed += 1
            }
        }
        assert!(
            passed > 300 && failed > 300 && compiled > 2500,
            "{passed} {failed} {compiled}"
        );
    }
    #[test]
    fn branches_by_hand() {
        for (body, compiled) in [
            (
                "if i % 2 == 0 { a = a + i } else if i % 3 == 0 { a = a - 1 } else { a = a + 2 }",
                1,
            ),
            ("if i == 60 { break }\n a = a + 1", 1),
            ("if i < 60 { continue }\n a = a + 1", 1),
            ("if !(i > 5 && i < 9 || i == 70) { a = a + 1 }", 1),
            ("if true { a = a + 1 } else { a = a - 1 }", 1),
            ("if false { a = 0 }\n a = a + 1", 1),
            ("a = a + 1\n break\n a = a / 0", 1),
            // The right side must not run, or it would divide by zero.
            ("if i == 0 || 10 / i > 2 { a = a + 1 }", 1),
            ("if i != 0 && 10 / i > 2 { a = a + 1 }", 1),
            ("if x > 0 { a = a + 1 }\n x = x * 2 - 3", 1),
            // Always false with NaN, except !=.
            (
                "if n < 1.0 { a = 0 }\n if !(n < 1.0) { a = a + 1 }\n if n != n { a = a + 2 }",
                1,
            ),
            // Left to the ordinary interpreter.
            ("if i { a = a + 1 }", 0),
            ("if i < x { a = a + 1 }", 0),
            ("if i > 5 { t = 1 }\n a = a + t", 0),
        ] {
            let src = format!(
                "var a = 1\nvar x = 1.75\nvar n = (1e308 * 10.0) - (1e308 * 10.0)\nfor i in 0..100 {{ //\n {body}\n}}"
            );
            let seen = agree_with_statements(&src, &["a", "x"]);
            assert_eq!(seen.1, compiled, "{body} {seen:?}");
        }
    }
    #[test]
    fn a_name_used_only_in_one_branch_may_be_taken_later() {
        let src = "var a = 1\nfn f(b) {\n var r = 0\n if b > 0 { t = 9 }\n var t0 = 0\n for i in 0..40 { if i > b { t = i + b; r = r + t } }\n return r\n}\nx = f(0)\nvar t = 5\ny = f(3)\nz = t";
        agree(src, &["x", "y", "z"]);
        let src = "var r = 0\nfor k in 0..3 {\n for i in 0..40 { if i > 2 { t = i; r = r + t } }\n}\nvar t = 5\nfor i in 0..40 { if i > 2 { t = i; r = r + t } }";
        assert_eq!(agree(src, &["r", "t"]).0[2], "39");
    }
    // 40 Int and 45 Float64 elements, with extreme values among them.
    const LISTS: &str = "var xs = []\nvar ys = []\nfor k in 0..40 { xs = push(xs, k * 7 % 31 - 9); 0 }\nfor k in 0..45 { ys = push(ys, k * 0.75 - 11); 0 }\nxs = set_at(xs, 33, 9223372036854775807)\nys = set_at(ys, 5, 1e308 * 10.0)\nys = set_at(ys, 6, 0.0 * (0.0 - 1.0))\n";
    #[test]
    fn random_array_loops_match_the_interpreter() {
        let mut r = Random(0xA77A1);
        let (mut failed, mut passed, mut compiled) = (0, 0, 0);
        for _ in 0..2500 {
            let ints = [
                "a",
                "b",
                "3",
                "1",
                "xs[b % 40]",
                "xs[a]",
                "len(xs)",
                "len(ys)",
                "xs[len(xs) - 1]",
            ];
            let reals = ["x", "y", "0.5", "2", "ys[b % 45]", "ys[a]", "ys[3]"];
            let head = r.pick(&[
                "i in 0..40",
                "i in 0..45",
                "x0 in xs",
                "x0 in ys",
                "i in (0 - 3)..40",
            ]);
            let bind = match head {
                "x0 in xs" => "a = x0 % 40",
                "x0 in ys" => "if x0 > 1 { y = x0 }",
                _ => "a = i\nb = b + xs[i] % 5",
            };
            let src = format!(
                "{LISTS}var a = 1\nvar b = 2\nvar x = 2.5\nvar y = 1.5\nfor {head} {{ //\n{bind}\n{}{}}}",
                r.body(&ints, &reals, 1),
                r.body(&ints, &reals, 0)
            );
            let (seen, n) = agree_with_statements(&src, &["a", "b", "x", "y"]);
            compiled += n;
            if seen[0].is_empty() {
                passed += 1
            } else {
                failed += 1
            }
        }
        assert!(
            passed > 300 && failed > 300 && compiled > 2000,
            "{passed} {failed} {compiled}"
        );
    }
    #[test]
    fn arrays_by_hand() {
        for (code, compiled, message) in [
            ("for i in 0..len(xs) { //\n a = a + xs[i] % 9\n}", 1, ""),
            (
                "for i in 0..41 { //\n a = a + xs[i] % 9\n}",
                1,
                "index out of bounds",
            ),
            (
                "for i in 0..40 { //\n a = a + xs[i - 1] % 9\n}",
                1,
                "index out of bounds",
            ),
            // The element is read even though nothing uses it.
            (
                "for i in 0..41 { //\n t = xs[i]\n a = a + 1\n}",
                1,
                "index out of bounds",
            ),
            (
                "for x in ys { //\n if x > 3 { break }\n a = a + 1\n}",
                1,
                "",
            ),
            ("for x in xs { //\n a = a + x\n}", 1, "integer overflow"),
            ("for x in xs { //\n a = a + len(ys)\n}", 1, ""),
            // The loop goes through the old array, whatever happens to the name.
            ("for x in xs { //\n xs = push(xs, 1)\n a = a + 1\n}", 0, ""),
            (
                "for x in words { //\n if x == \"b\" { a = a + 1 }\n}",
                0,
                "",
            ),
            (
                "for i in 0..40 { //\n if words[i] == \"b\" { a = a + 1 }\n}",
                0,
                "",
            ),
            ("for i in 0..40 { //\n a = a + len(words)\n}", 0, ""),
            (
                "for i in 0..40 { //\n a = a + xs[1.5]\n}",
                0,
                "expected Int",
            ),
            ("for i in 0..40 { //\n xs = i\n}", 0, "expected Array"),
        ] {
            let src = format!(
                "{LISTS}var a = 1\nvar words = []\nfor k in 0..40 {{ words = push(words, \"b\"); 0 }}\n{code}"
            );
            let (seen, n) = agree_with_statements(&src, &["a", "xs"]);
            assert_eq!(n, compiled, "{code} {seen:?}");
            assert!(seen[0].contains(message), "{code} {seen:?}");
            assert_eq!(seen[0].is_empty(), message.is_empty(), "{code} {seen:?}");
        }
    }
    #[test]
    fn an_array_may_change_between_runs_of_a_loop() {
        // It grows and moves, then mixes in Float64 and text, which only the interpreter reads.
        let src = "var t = 0.0\nvar n = 0\nvar xs = []\nfor k in 0..40 { xs = push(xs, k); 0 }\nfor k in 0..6 {\n for i in 0..len(xs) { if xs[i] > 3 { n = n + 1 } }\n for x in xs { if x > 30 { n = n + 1 } }\n for j in 0..500 { xs = push(xs, j); 0 }\n if k == 3 { xs = set_at(xs, 0, 0.5) }\n}\nfor k in 0..2 {\n for x in xs { t = t + 1 }\n xs = set_at(xs, 1, \"text\")\n}";
        let (seen, compiled) = agree(src, &["n", "t"]);
        assert!(seen[0].is_empty() && compiled == 2, "{compiled} {seen:?}");
        // The same loop over Int, Float64 and Int again.
        let src = format!(
            "{LISTS}fn f(v) {{\n var n = 0\n for x in v {{ if x > 1 {{ n = n + 1 }} }}\n for i in 0..len(v) {{ if v[i] > 2 {{ n = n + 1 }} }}\n return n\n}}\na = f(xs)\nb = f(ys)\nc = f(xs)"
        );
        let (seen, compiled) = agree(&src, &["a", "b", "c"]);
        assert!(seen[0].is_empty() && compiled == 4, "{compiled} {seen:?}");
    }
    #[test]
    fn random_while_loops_match_the_interpreter() {
        let mut r = Random(0x3417E);
        let (mut failed, mut passed, mut compiled) = (0, 0, 0);
        for _ in 0..1500 {
            let ints = ["i", "i", "a", "b", "1", "3", "50", "0", "xs[b % 40]"];
            let reals = ["x", "y", "0.5", "2", "1.25", "ys[i]"];
            let src = format!(
                "{LISTS}var i = 0\nvar a = {}\nvar b = 2\nvar x = 2.5\nvar y = 1.5\nwhile i < {} && ({} || true) {{ //\ni = i + 1\n{}{}}}",
                r.pick(&["1", "7", "9223372036854775807"]),
                r.pick(&["20", "31", "32", "33", "70", "400"]),
                r.test(&ints, &reals, 1),
                r.body(&ints, &reals, 1),
                r.body(&ints, &reals, 0)
            );
            let (seen, n) = agree_with_statements(&src, &["i", "a", "b", "x", "y"]);
            compiled += n;
            if seen[0].is_empty() {
                passed += 1
            } else {
                failed += 1
            }
        }
        assert!(
            passed > 200 && failed > 200 && compiled > 400,
            "{passed} {failed} {compiled}"
        );
    }
    #[test]
    fn while_loops_by_hand() {
        for (code, compiled, message) in [
            ("while a < 5000 { //\n a = a + 3\n}", 1, ""),
            ("while a < 200000 { //\n a = a + 1\n}", 1, ""),
            (
                "while true { //\n a = a + 1\n if a > 900 { break }\n}",
                1,
                "",
            ),
            (
                "while a < 900 { //\n a = a + 1\n if a % 2 == 0 { continue }\n b = b + a\n}",
                1,
                "",
            ),
            // Ends before it is worth a plan.
            ("while a < 20 { //\n a = a + 1\n}", 0, ""),
            (
                "while true { //\n a = a + 1\n b = b + 10 / (700 - a)\n}",
                1,
                "division by zero",
            ),
            (
                "while 10 / (300 - a) < 99 { //\n a = a + 1\n}",
                1,
                "division by zero",
            ),
            ("while a { //\n a = a + 1\n}", 0, "expected Bool"),
            (
                "while a < 90 { //\n a = a + 1\n words = push(words, 1)\n}",
                0,
                "",
            ),
        ] {
            let src = format!("var a = 1\nvar b = 0\nvar words = []\n{code}\nb = b + 1");
            let (seen, n) = agree_with_statements(&src, &["a", "b", "words"]);
            assert_eq!(n, compiled, "{code} {seen:?}");
            assert!(seen[0].contains(message), "{code} {seen:?}");
            assert_eq!(seen[0].is_empty(), message.is_empty(), "{code} {seen:?}");
        }
    }
}
