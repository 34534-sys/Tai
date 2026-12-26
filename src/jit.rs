// Machine code for hot number loops and functions. The interpreter stays the reference:
// compiled code only reports "this failed", and the interpreter then runs the work again to
// produce the error. All use of Cranelift, and of the memory it fills, is in this file.
use super::*;
use std::{
    cell::{Cell, RefCell},
    sync::OnceLock,
};
/// (start, end, registers) -> DONE, FAILED, STOPPED or ANSWER.
pub type LoopCode = unsafe extern "C" fn(i64, i64, *mut i64) -> i32;
/// (arguments, depth, answer) -> 0 on success.
pub type CallCode = unsafe extern "C" fn(*const i64, i64, *mut i64) -> i32;

pub const DONE: i32 = 0;
pub const FAILED: i32 = 1;
const STOPPED: i32 = 2;
/// The loop ran `return`, and the answer is in the first register.
pub const ANSWER: i32 = 3;

// Interpreting this many operations takes about half as long as the first compilation, and
// longer than those after it.
const HOT_OPERATIONS: u64 = 50_000;
const MOST_LOOPS: usize = 256;

/// One loop of the program: the plan from its last run, and how hot it is.
pub struct Site {
    pub plan: ir::Plan,
    code: Cell<Code<LoopCode>>,
    registers: RefCell<Vec<i64>>,
}
/// What a loop was found to be.
#[derive(Clone)]
pub enum Known {
    /// Nothing yet, after this many rounds.
    Seen(u32),
    Site(Rc<Site>),
    /// Does more than arithmetic, whatever the types are.
    Other,
}
/// Rounds after which a loop is looked at. A plan costs about as much as so many rounds.
pub const ENOUGH: u32 = 32;
impl Site {
    /// Runs a part of the rounds, of which `left` are still to come: as machine code when
    /// the loop is hot. None: one of them fails, and nothing has happened.
    fn run(
        &self,
        vm: &mut Vm,
        range: std::ops::Range<i64>,
        left: u64,
        source: Option<&Buffer>,
    ) -> Option<ir::Ran> {
        let plan = &self.plan;
        if let Code::Cold(work) = self.code.get() {
            // Rounds with a loop inside take longer than this, which shows when they run.
            let soon = left.saturating_mul(plan.ops.len() as u64);
            let code = vm
                .jit
                .borrow_mut()
                .loop_code(plan, work.saturating_add(soon));
            if let Code::Cold(_) = code {
                let mut work = work;
                let most = vm.jit.borrow().limit;
                let ran = plan.execute(vm, range, source, &mut work, most);
                self.code.set(Code::Cold(work));
                return ran;
            }
            self.code.set(code)
        }
        let Code::Ready(code) = self.code.get() else {
            return plan.execute(vm, range, source, &mut 0, u64::MAX);
        };
        let mut registers = self.registers.borrow_mut();
        for (n, r) in &plan.captures {
            registers[*r] = plan.slots[*r].kind.word(&vm.stack[vm.find(n)?].1.0)?
        }
        if let Some(r) = plan.random {
            registers[r] = vm.rng as i64
        }
        let mut at = plan.slots.len();
        plan.views(vm, source, |x| {
            registers[at] = x;
            at += 1
        })?;
        // SAFETY: the code was made for this plan, whose slots and arrays `registers` has
        // room for, and the engine that owns it lives as long as the Vm. The arrays cannot
        // move while it runs, and it checks every index.
        let end = match unsafe { code(range.start, range.end, registers.as_mut_ptr()) } {
            DONE => ir::End::Rounds,
            STOPPED => ir::End::Stopped,
            // The variables end with the function.
            ANSWER => {
                if let Some(r) = plan.random {
                    vm.rng = registers[r] as u64
                }
                return Some(ir::Ran::Done(ir::End::Answer(
                    plan.answer?.value(registers[0]),
                )));
            }
            // It leaves the state before the failed round, and its number.
            _ if plan.stores() => {
                self.leave(vm, &registers)?;
                return Some(ir::Ran::Until(registers[0]));
            }
            _ => return None,
        };
        self.leave(vm, &registers)?;
        Some(ir::Ran::Done(end))
    }
    /// Puts what the machine code left in the registers into the variables.
    fn leave(&self, vm: &mut Vm, registers: &[i64]) -> Option<()> {
        let plan = &self.plan;
        for (n, r) in &plan.captures {
            if plan.writes.contains(r) {
                let at = vm.find(n)?;
                vm.stack[at].1.0 = plan.slots[*r].kind.value(registers[*r])
            }
        }
        if let Some(r) = plan.random {
            vm.rng = registers[r] as u64
        }
        Some(())
    }
}
/// How far a loop came without the interpreter.
pub enum Fast {
    Done,
    /// `return` in the loop.
    Answer(Value),
    /// It failed, and all variables are as they were then.
    Failed(String),
    /// The rounds from this one on must run one statement at a time. For `while`: that
    /// many rounds, before asking again.
    From(i64),
}
impl Vm {
    /// Runs the rounds of a loop: as machine code when hot, else plain arithmetic by the
    /// interpreter made for it.
    // Out of line, because growing the main interpreter function slows every program.
    #[inline(never)]
    pub fn fast_loop(
        &mut self,
        id: Loop,
        input: &Rc<str>,
        range: std::ops::Range<i64>,
        source: Option<&Rc<Buffer>>,
        body: &Block,
    ) -> Fast {
        // Working in parts limits what an error repeats.
        const MOST: i64 = 1 << 16;
        let mut from = range.start;
        let left = range.end.saturating_sub(from).max(0) as u64;
        let seen = u64::from(self.jit.borrow().seen(id)).saturating_add(left);
        if seen < u64::from(ENOUGH) {
            let mut jit = self.jit.borrow_mut();
            jit.note(id, left as i64);
            if !jit.at_once(id) {
                return Fast::From(from);
            }
            drop(jit);
            return self.hot_loop(id, input, range, source, body);
        }
        let over = source.map_or(ir::Over::Range, |b| ir::Over::Array(b));
        let Some(site) = self.site(id, input, over, body) else {
            return self.hot_loop(id, input, range, source, body);
        };
        let mut size = MOST;
        while from < range.end {
            let to = range.end.min(from.saturating_add(size));
            let left = range.end.saturating_sub(from) as u64;
            match site.run(self, from..to, left, over.array()) {
                Some(ir::Ran::Done(ir::End::Rounds)) => from = to,
                Some(ir::Ran::Done(ir::End::Stopped)) => return Fast::Done,
                Some(ir::Ran::Done(ir::End::Answer(x))) => return Fast::Answer(x),
                Some(ir::Ran::Paused(i)) => from = i,
                Some(ir::Ran::Until(i)) => return Fast::From(i),
                // Halves find the round that fails, and repeat about as much as was done.
                None if to - from > 1 => size = (to - from) / 2,
                None => return Fast::From(from),
            }
        }
        Fast::Done
    }
    /// The same for the rest of a `while` loop, after some rounds since the last time.
    #[inline(never)]
    pub fn fast_while(&mut self, id: Loop, condition: &Expr, body: &Block, rounds: i64) -> Fast {
        // All state is in outer variables, so the loop can move between interpreter and
        // machine code after any round.
        const MOST: i64 = 1 << 16;
        self.jit.borrow_mut().note(id, rounds);
        if self.jit.borrow().seen(id) < ENOUGH {
            return self.hot_while(id, condition, body);
        }
        let over = ir::Over::While(condition);
        let (mut rounds, mut fails) = (64, false);
        let Some(site) = self.site(id, "while", over, body) else {
            return self.hot_while(id, condition, body);
        };
        loop {
            match site.run(self, 0..rounds, rounds as u64, None) {
                Some(ir::Ran::Done(ir::End::Stopped)) => return Fast::Done,
                Some(ir::Ran::Done(ir::End::Answer(x))) => return Fast::Answer(x),
                Some(ir::Ran::Done(ir::End::Rounds)) if fails => {}
                Some(ir::Ran::Done(ir::End::Rounds)) => rounds = (rounds * 4).min(MOST),
                Some(ir::Ran::Paused(_)) => {}
                None if rounds > 1 => (rounds, fails) = (rounds / 2, true),
                Some(ir::Ran::Until(_)) | None => return Fast::From(i64::MAX),
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Auto,
    Off,
    Always,
    /// Not even the interpreter for plans, as something to compare with.
    #[cfg(test)]
    Plain,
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
static FORBIDDEN: OnceLock<()> = OnceLock::new();
/// No machine code in this process from now on, whatever TAI_JIT says.
pub fn forbid() {
    let _ = FORBIDDEN.set(());
}
fn chosen() -> Mode {
    match FORBIDDEN.get() {
        Some(()) => Mode::Off,
        None => setting().clone().unwrap_or(Mode::Off),
    }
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
pub enum State {
    #[default]
    Untried,
    Ready(Box<engine::Engine>),
    Unavailable,
}
impl State {
    pub fn get(&mut self) -> Option<&mut engine::Engine> {
        if let Self::Untried = self {
            *self = engine::Engine::new().map_or(Self::Unavailable, |e| Self::Ready(Box::new(e)))
        }
        match self {
            Self::Ready(engine) => Some(engine),
            _ => None,
        }
    }
}
pub struct Jit {
    mode: Mode,
    /// Operations after which code is worth compiling.
    limit: u64,
    pub engine: State,
    loops: HashMap<Vec<u64>, Code<LoopCode>>,
    /// By the number of the loop.
    sites: Vec<Known>,
    /// For all loops and functions that do more than arithmetic.
    pub hot: hot::Hot,
    /// Which of the two kinds of code to make: for arithmetic, and for any values.
    kinds: [bool; 2],
    /// Loops and functions.
    #[cfg(test)]
    pub compiled: [usize; 2],
}
impl Default for Jit {
    fn default() -> Self {
        Self::new(chosen())
    }
}
impl Jit {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            limit: HOT_OPERATIONS,
            engine: State::Untried,
            loops: HashMap::new(),
            sites: vec![],
            hot: hot::Hot::default(),
            // Code for arithmetic looks for nobody who wants to stop it.
            kinds: [!notebook::on(), true],
            #[cfg(test)]
            compiled: [0; 2],
        }
    }
    /// Only what `hot` does, for its tests.
    #[cfg(any(test, debug_assertions))]
    pub fn for_any_values(mode: Mode, limit: u64) -> Self {
        Self {
            limit,
            kinds: [false, true],
            ..Self::new(mode)
        }
    }
    /// Whether to compile everything at once, for tests.
    pub fn always(&self) -> bool {
        self.mode == Mode::Always
    }
    pub fn off(&self) -> bool {
        self.mode == Mode::Off || self.plain() || matches!(self.engine, State::Unavailable)
    }
    fn hot(&self, work: u64) -> bool {
        self.always() || work >= self.limit
    }
    /// Whether loops of plain arithmetic get plans.
    pub fn numbers(&self) -> bool {
        !self.plain() && self.kinds[0]
    }
    pub fn plain(&self) -> bool {
        #[cfg(test)]
        return self.mode == Mode::Plain;
        #[cfg(not(test))]
        false
    }
    fn compile<F>(&mut self, make: impl FnOnce(&mut engine::Engine) -> Option<F>) -> Code<F> {
        let code = self.engine.get().and_then(make);
        code.map_or(Code::Never, Code::Ready)
    }
    /// The work after which code for any values is worth making. None: it is never made.
    pub fn any_limit(&self) -> Option<u64> {
        if self.off() || !self.kinds[1] {
            None
        } else if self.always() {
            Some(0)
        } else {
            #[cfg(test)]
            return Some(self.limit.min(hot::HOT));
            #[cfg(not(test))]
            Some(hot::HOT)
        }
    }
    /// Whether the code for any values comes first. With everything compiled it takes
    /// turns, so that tests see both kinds, and loops that begin in the interpreter.
    fn at_once(&self, id: Loop) -> bool {
        self.always() && self.kinds[1] && (!self.kinds[0] || id.0.is_multiple_of(2))
    }
    pub fn known(&self, id: Loop) -> Known {
        self.sites.get(id.0).cloned().unwrap_or(Known::Seen(0))
    }
    /// The rounds of a loop that nothing is known about, and `ENOUGH` for all others.
    pub fn seen(&self, id: Loop) -> u32 {
        match self.sites.get(id.0) {
            Some(Known::Seen(rounds)) => *rounds,
            Some(_) => ENOUGH,
            None => 0,
        }
    }
    /// The rounds of a `while` loop before `fast_while` is of any use.
    pub fn wait(&self, id: Loop) -> i64 {
        match self.sites.get(id.0) {
            Some(Known::Site(_)) => 0,
            Some(Known::Other) => self.hot.wait(id),
            _ if self.at_once(id) => 0,
            _ => i64::from(ENOUGH - self.seen(id)),
        }
    }
    /// Counts copies in the rounds of a loop, which code may not need.
    pub fn copied(&mut self, id: Loop, work: u64, body: &Block) {
        if work > 0 {
            let limit = self.loop_limit();
            self.hot.copied(id, work, body, limit)
        }
    }
    /// The same limit as for functions.
    pub fn loop_limit(&self) -> Option<u64> {
        #[cfg(test)]
        if self.hot.only_functions {
            return None;
        }
        self.any_limit()
    }
    /// Remembers rounds that the interpreter ran.
    pub fn note(&mut self, id: Loop, rounds: i64) {
        match self.sites.get(id.0) {
            Some(Known::Site(_)) => {}
            Some(Known::Other) => self.hot.note(id, rounds as u64),
            _ => {
                let all = i64::from(self.seen(id)).saturating_add(rounds);
                self.set(id, Known::Seen(all.min(i64::from(ENOUGH)) as u32))
            }
        }
    }
    pub fn set(&mut self, id: Loop, known: Known) {
        if self.sites.len() <= id.0 {
            self.sites.resize(id.0 + 1, Known::Seen(0))
        }
        self.sites[id.0] = known
    }
    pub fn remember(&mut self, id: Loop, plan: ir::Plan) -> Rc<Site> {
        let site = Rc::new(Site {
            registers: RefCell::new(vec![0; plan.slots.len() + 2 * plan.arrays.len()]),
            code: Cell::new(Code::Cold(0)),
            plan,
        });
        self.set(id, Known::Site(site.clone()));
        site
    }
    fn loop_code(&mut self, plan: &ir::Plan, work: u64) -> Code<LoopCode> {
        if self.off() {
            return Code::Never;
        }
        if !self.hot(work) {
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
        #[cfg(test)]
        {
            self.compiled[0] += usize::from(matches!(code, Code::Ready(_)))
        }
        self.loops.insert(key, code);
        code
    }
    /// What to use for the next call of a function that has been interpreted this long.
    pub fn call_code(&mut self, plan: &ir::Plan, work: u64) -> Code<CallCode> {
        if self.off() {
            Code::Never
        } else if self.hot(work) {
            let code = self.compile(|e| e.function(plan));
            #[cfg(test)]
            {
                self.compiled[1] += usize::from(matches!(code, Code::Ready(_)))
            }
            code
        } else {
            Code::Cold(work)
        }
    }
}

/// What a call of code from outside may take of the stack.
#[derive(Clone, Copy)]
pub struct Room {
    /// The most calls inside each other, and the bytes for each.
    pub calls: usize,
    pub frame: usize,
}
impl Room {
    /// Whether there is so much for code that is called at this depth.
    pub fn is_there(self, vm: &Vm) -> bool {
        let calls = self.calls.min(fast::DEEPEST.saturating_sub(vm.depth));
        vm.end.after(calls, self.frame)
    }
}
#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
pub mod engine {
    use super::*;
    pub enum Engine {}
    impl Engine {
        pub fn new() -> Option<Self> {
            None
        }
        pub fn number_loop(&mut self, _: &ir::Plan) -> Option<LoopCode> {
            match *self {}
        }
        pub fn function(&mut self, _: &ir::Plan) -> Option<CallCode> {
            match *self {}
        }
        pub fn program(&mut self, _: &code::Program, _: &mut Shared) -> Option<(*const u8, Room)> {
            match *self {}
        }
    }
    pub struct Shared {
        pub ctx: Box<support::Ctx>,
    }
    impl Shared {
        pub fn new() -> Option<Self> {
            None
        }
    }
}
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
pub mod engine {
    use super::*;
    use crate::ir::{Init, Inst, Kind, Math, Number, Op, Test};
    use cranelift_codegen::{
        Context,
        ir::{
            AbiParam, Block, FuncRef, InstBuilder, MemFlagsData, Signature, Type, Value as V,
            condcodes::{FloatCC, IntCC},
            types::{F64, I32, I64},
        },
        isa::CallConv,
        settings::{self, Configurable},
    };
    use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
    use cranelift_jit::{JITBuilder, JITModule};
    use cranelift_module::{FuncId, Linkage, Module, ModuleError};
    pub use emit::Shared;

    // The same `%` as the interpreter: neither CPU has an instruction for it.
    pub extern "C" fn remainder(a: f64, b: f64) -> f64 {
        a % b
    }
    // The same functions as the interpreter, so the last digit agrees too.
    pub extern "C" fn sin(x: f64) -> f64 {
        Math::Sin.eval(x)
    }
    pub extern "C" fn cos(x: f64) -> f64 {
        Math::Cos.eval(x)
    }
    pub extern "C" fn exp(x: f64) -> f64 {
        Math::Exp.eval(x)
    }
    pub extern "C" fn log(x: f64) -> f64 {
        Math::Log.eval(x)
    }
    pub extern "C" fn power(x: f64, y: f64) -> f64 {
        crate::math::power(x, y)
    }
    pub extern "C" fn round(x: f64) -> f64 {
        x.round()
    }
    // Where the code goes on a Mac. Signed programs may run new code only from memory made
    // with MAP_JIT, and need the entitlement com.apple.security.cs.allow-jit. Without it
    // the system refuses this memory, but with ordinary memory it would end the program.
    #[cfg(target_os = "macos")]
    pub mod memory {
        use cranelift_jit::{BranchProtection, JITMemoryKind, JITMemoryProvider};
        use cranelift_module::ModuleResult;
        use std::io;
        // Address space only. Pages take real memory when written.
        const SIZE: usize = 16 << 20;
        pub struct Memory {
            // An address, because a pointer is not Send. Zero after release.
            start: usize,
            used: usize,
            /// Where code begins that cannot run yet.
            new: usize,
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
                        new: 0,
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
                // Nobody writes to older code any more.
                let from = (self.start + self.new) as *mut _;
                // SAFETY: the range is mapped.
                unsafe { sys_icache_invalidate(from, self.used - self.new) };
                self.new = self.used;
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
    pub mod memory {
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
        pub module: Option<JITModule>,
        pub context: Context,
        pub builder: FunctionBuilderContext,
        pub count: usize,
        /// A function could not be made, for example because there is no room for more code.
        /// Another one may call it, so nothing new can be finished. Older code still runs.
        pub full: bool,
        /// The bytes that the largest frame since the last look takes.
        pub frame: usize,
        /// Whether the maker in Tai makes the code.
        own: bool,
        /// The functions there is room for.
        #[cfg(test)]
        pub most: usize,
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
    /// About how many bytes a call of this code takes.
    fn frame(made: &Context) -> usize {
        let layout = made.compiled_code().and_then(|c| c.buffer.frame_layout());
        let own = layout.map_or(0, |x| x.frame_to_fp_offset as usize);
        // Where it returns to, and arguments that found no register.
        own + 64 + 16 * made.func.signature.params.len()
    }
    impl Engine {
        pub fn new() -> Option<Self> {
            #[cfg(not(target_os = "macos"))]
            if !executable_memory() {
                return None;
            }
            let mut flags = settings::builder();
            flags.set("opt_level", "speed").ok()?;
            // Looks for mistakes in the code that this program writes, which tests do.
            let check = cfg!(debug_assertions).to_string();
            flags.set("enable_verifier", &check).ok()?;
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
                full: false,
                frame: 0,
                own: own::wanted(),
                #[cfg(test)]
                most: usize::MAX,
            })
        }
        // Declares a function and fills its body. Not runnable before `finish`.
        pub fn define(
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
            let mut body_builder = Body {
                b,
                entry,
                failed,
                call: module.target_config().default_call_conv,
            };
            body(&mut body_builder, module, id);
            let mut b = body_builder.b;
            b.seal_all_blocks();
            b.finalize(module.target_config());
            self.fill(id)?;
            Some(id)
        }
        /// Makes the code of a function from what is in the context.
        pub fn fill(&mut self, id: FuncId) -> Option<()> {
            let module = self.module.as_mut()?;
            #[cfg(test)]
            {
                self.full |= self.count > self.most
            }
            if !self.full && self.own {
                let params = self.context.func.signature.params.len();
                let made = own::make(&self.context.func);
                debug_assert!(
                    made.is_ok(),
                    "{:?}\n{}",
                    made.err(),
                    self.context.func.display()
                );
                let done = made.ok().and_then(|x| {
                    self.frame = self.frame.max(x.frame + 64 + 16 * params);
                    module
                        .define_function_bytes(id, 16, &x.bytes, &x.calls)
                        .ok()
                });
                self.full = done.is_none()
            } else if !self.full {
                let done = module.define_function(id, &mut self.context);
                // Room can run out. Anything else is a mistake of whoever wrote the body.
                debug_assert!(
                    !matches!(done, Err(ModuleError::Compilation(_))),
                    "{done:?}\n{}",
                    self.context.func.display()
                );
                self.full = done.is_err();
                self.frame = self.frame.max(frame(&self.context));
            }
            module.clear_context(&mut self.context);
            (!self.full).then_some(())
        }
        pub fn finish(&mut self, id: FuncId) -> Option<*const u8> {
            if self.full {
                return None;
            }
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
            let id = self.define(sig, |body, _, _| {
                let [start, end, registers] = body.params();
                let mut parts = body.parts(plan, Around::Loop(registers));
                let flags = MemFlagsData::trusted();
                let captures = plan.captures.iter().map(|c| c.1);
                for r in captures.chain(plan.random) {
                    let kind = ty(plan.slots[r].kind);
                    let x = body.b.ins().load(kind, flags, registers, at(r));
                    body.b.def_var(parts.vars[r], x)
                }
                for a in 0..plan.arrays.len() {
                    let view = [0, 1].map(|part| {
                        let from = at(plan.slots.len() + 2 * a + part);
                        body.b.ins().load(I64, flags, registers, from)
                    });
                    parts.arrays.push(view)
                }
                body.b.def_var(parts.vars[0], start);
                // Test at the end of each round, so a round has one jump.
                let (round, done) = (body.block(), body.block());
                let any = body.b.ins().icmp(IntCC::SignedLessThan, start, end);
                body.b.ins().brif(any, round, &[], done, &[]);
                body.b.switch_to_block(round);
                // What a failed round must put back.
                let stores = plan.stores();
                let mut before = vec![];
                if stores {
                    for &r in &plan.writes {
                        let old = body.b.declare_var(ty(plan.slots[r].kind));
                        let x = body.b.use_var(parts.vars[r]);
                        body.b.def_var(old, x);
                        before.push((r, old))
                    }
                    for op in &plan.ops {
                        if let Inst::Store(a, ..) = *op {
                            let kind = plan.arrays[a].kind;
                            let old = [I64, ty(kind)].map(|t| body.b.declare_var(t));
                            for (old, kind) in old.into_iter().zip([Kind::Int, kind]) {
                                let zero = body.zero(kind);
                                body.b.def_var(old, zero)
                            }
                            parts.undo.push(old)
                        }
                    }
                }
                body.instructions(&mut parts);
                let vars = &parts.vars;
                let i = body.b.use_var(vars[0]);
                // Cannot pass i64::MAX, because i is below `end`.
                let i = body.b.ins().iadd_imm_s(i, 1);
                body.b.def_var(vars[0], i);
                let more = body.b.ins().icmp(IntCC::SignedLessThan, i, end);
                body.b.ins().brif(more, round, &[], done, &[]);
                let ends = [(Some(done), DONE), (parts.stopped, STOPPED)];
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
                // The newest first, for elements stored twice.
                for &[to, old] in parts.undo.iter().rev() {
                    let (put, next) = (body.block(), body.block());
                    let to = body.b.use_var(to);
                    body.b.ins().brif(to, put, &[], next, &[]);
                    body.b.switch_to_block(put);
                    let old = body.b.use_var(old);
                    body.b.ins().store(flags, old, to, 0);
                    body.b.ins().jump(next, &[]);
                    body.b.switch_to_block(next)
                }
                for (r, old) in before {
                    let x = body.b.use_var(old);
                    body.b.ins().store(flags, x, registers, at(r));
                }
                if stores {
                    let i = body.b.use_var(vars[0]);
                    body.b.ins().store(flags, i, registers, at(0));
                }
                body.status(FAILED)
            })?;
            let code = self.finish(id)?;
            // SAFETY: the function was built with entry_signature, which matches LoopCode.
            Some(unsafe { std::mem::transmute::<*const u8, LoopCode>(code) })
        }
        pub fn function(&mut self, plan: &ir::Plan) -> Option<CallCode> {
            let _writing = memory::Writing::start();
            let (count, answer) = (plan.parameters(), plan.answer?);
            let kinds: Vec<_> = plan.slots[..count].iter().map(|s| ty(s.kind)).collect();
            // Calls itself with two results in registers. That is not a C signature, so
            // a small entry function wraps it.
            let mut sig = Signature::new(CallConv::Tail);
            sig.params = kinds.iter().map(|&t| AbiParam::new(t)).collect();
            sig.params.push(AbiParam::new(I64));
            sig.returns = vec![AbiParam::new(ty(answer)), AbiParam::new(I32)];
            self.frame = 0;
            let inner = self.define(sig, |body, module, id| {
                let own = module.declare_func_in_func(id, body.b.func);
                let given = body.b.block_params(body.entry).to_vec();
                let depth = given[count];
                // Counts the calls that are written out as if every one of them ran.
                let deepest = (fast::DEEPEST - plan.nested) as i64;
                let deep = body
                    .b
                    .ins()
                    .icmp_imm_s(IntCC::SignedGreaterThan, depth, deepest);
                body.fail_if(deep);
                let mut parts = body.parts(plan, Around::Function(own, depth));
                for (&var, &x) in parts.vars.iter().zip(&given[..count]) {
                    body.b.def_var(var, x)
                }
                body.instructions(&mut parts);
                // Every way through the function has ended in `return`.
                body.b.ins().jump(body.failed, &[]);
                body.b.switch_to_block(body.failed);
                let zero = body.zero(answer);
                body.answer(zero, 1)
            })?;
            if self.frame > fast::FRAME {
                return None;
            }
            let sig = self.entry_signature()?;
            let id = self.define(sig, |body, module, _| {
                let inner = module.declare_func_in_func(inner, body.b.func);
                let [from, depth, result] = body.params();
                let flags = MemFlagsData::trusted();
                let mut args: Vec<_> = kinds
                    .iter()
                    .enumerate()
                    .map(|(i, &t)| body.b.ins().load(t, flags, from, at(i)))
                    .collect();
                args.push(depth);
                let call = body.b.ins().call(inner, &args);
                let results = body.b.inst_results(call);
                let (v, status) = (results[0], results[1]);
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
    fn ty(kind: Kind) -> Type {
        match kind {
            Kind::Float => F64,
            Kind::Int | Kind::Bool => I64,
        }
    }
    /// Where a register is in memory.
    fn at(r: usize) -> i32 {
        i32::try_from(r * 8).unwrap_or(i32::MAX)
    }

    /// What the instructions of a plan are part of.
    enum Around {
        /// The address of the registers.
        Loop(V),
        /// The function itself, and how deep the current call is.
        Function(FuncRef, V),
    }
    struct Parts<'p> {
        plan: &'p ir::Plan,
        around: Around,
        vars: Vec<Variable>,
        /// Address and length.
        arrays: Vec<[V; 2]>,
        /// For each store the address, 0 when it did not run, and the old element.
        undo: Vec<[Variable; 2]>,
        stopped: Option<Block>,
    }
    /// A sum, difference or product, and whether it does not fit. `sign` is `y`, or any number
    /// on the same side of zero, when that is known. A comparison goes right into a branch,
    /// unlike the answer of `sadd_overflow`, which Cranelift puts into a register first.
    pub fn checked(b: &mut FunctionBuilder, op: Op, x: V, y: V, sign: Option<i64>) -> (V, V) {
        match (op, sign) {
            (Op::Mul, _) if cfg!(target_arch = "aarch64") => {
                let (low, high) = (b.ins().imul(x, y), b.ins().smulhi(x, y));
                let sign = b.ins().sshr_imm_u(low, 63);
                (low, b.ins().icmp(IntCC::NotEqual, high, sign))
            }
            (Op::Mul, _) => b.ins().smul_overflow(x, y),
            (Op::Sub, None) => b.ins().ssub_overflow(x, y),
            (Op::Sub, Some(c)) => {
                let v = b.ins().isub(x, y);
                (v, b.ins().icmp(moved(c > 0), v, x))
            }
            (_, None) => b.ins().sadd_overflow(x, y),
            (_, Some(c)) => {
                let v = b.ins().iadd(x, y);
                (v, b.ins().icmp(moved(c < 0), v, x))
            }
        }
    }
    /// How a number compares with itself after a step the wrong way.
    fn moved(down: bool) -> IntCC {
        if down {
            IntCC::SignedGreaterThan
        } else {
            IntCC::SignedLessThan
        }
    }
    pub struct Body<'a> {
        pub b: FunctionBuilder<'a>,
        entry: Block,
        pub failed: Block,
        /// How the CPU calls C functions.
        call: CallConv,
    }
    impl Body<'_> {
        pub fn params<const N: usize>(&self) -> [V; N] {
            std::array::from_fn(|i| self.b.block_params(self.entry)[i])
        }
        fn block(&mut self) -> Block {
            self.b.create_block()
        }
        pub fn int(&mut self, x: i64) -> V {
            self.b.ins().iconst(I64, x)
        }
        fn zero(&mut self, kind: Kind) -> V {
            match kind {
                Kind::Float => self.b.ins().f64const(0.),
                Kind::Int | Kind::Bool => self.int(0),
            }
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
        /// Address of an element of an array of 8-byte numbers.
        fn element(&mut self, [data, len]: [V; 2], i: V) -> V {
            // Unsigned, so a negative index is outside too.
            let outside = self.b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, i, len);
            self.fail_if(outside);
            let offset = self.b.ins().ishl_imm_u(i, 3);
            self.b.ins().iadd(data, offset)
        }
        fn compare(&mut self, kind: Kind, test: Test, a: V, b: V) -> V {
            match kind {
                Kind::Int | Kind::Bool => {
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
                Op::Add | Op::Sub | Op::Mul => checked(&mut self.b, op, x, y, constant),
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
        /// Calls a function from numbers to a number.
        fn outside(&mut self, f: usize, args: &[V]) -> V {
            // The one of the entry function, because this may be a function that is called
            // in another way.
            let mut sig = Signature::new(self.call);
            sig.params = vec![AbiParam::new(F64); args.len()];
            sig.returns = vec![AbiParam::new(F64)];
            let sig = self.b.import_signature(sig);
            let f = self.int(f as i64);
            let call = self.b.ins().call_indirect(sig, f, args);
            self.b.inst_results(call)[0]
        }
        fn real(&mut self, op: Op, x: V, y: V) -> V {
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
                    let f = remainder as extern "C" fn(f64, f64) -> f64;
                    self.outside(f as usize, &[x, y])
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
            self.outside(f as usize, &[x])
        }
        /// A register as Float64.
        fn float(&mut self, p: &Parts, r: usize) -> V {
            let x = self.b.use_var(p.vars[r]);
            match p.plan.slots[r].kind {
                Kind::Float => x,
                Kind::Int | Kind::Bool => self.b.ins().fcvt_from_sint(F64, x),
            }
        }
        fn parts<'p>(&mut self, plan: &'p ir::Plan, around: Around) -> Parts<'p> {
            let vars: Vec<_> = plan
                .slots
                .iter()
                .map(|s| self.b.declare_var(ty(s.kind)))
                .collect();
            for (slot, &var) in plan.slots.iter().zip(&vars) {
                if let Init::Constant(x) = slot.init {
                    let x = match x {
                        Number::I(x) => self.int(x),
                        Number::F(x) => self.b.ins().f64const(x),
                    };
                    self.b.def_var(var, x)
                }
            }
            Parts {
                plan,
                around,
                vars,
                arrays: vec![],
                undo: vec![],
                stopped: None,
            }
        }
        /// All instructions of a plan. What comes after them goes on from the last one.
        fn instructions(&mut self, p: &mut Parts) {
            let plan = p.plan;
            let flags = MemFlagsData::trusted();
            let mut store = 0;
            // Every place that a jump goes to starts a block.
            let mut starts = vec![None; plan.ops.len() + 1];
            for op in &plan.ops {
                if let Inst::Jump(to) | Inst::Branch { to, .. } = *op {
                    starts[to].get_or_insert_with(|| self.block());
                }
            }
            // False after a jump, where nothing falls through.
            let mut open = true;
            for (&op, start) in plan.ops.iter().zip(&starts) {
                let this = store;
                store += usize::from(matches!(op, Inst::Store(..)));
                if let Some(start) = *start {
                    if open {
                        self.b.ins().jump(start, &[]);
                    }
                    self.b.switch_to_block(start);
                    open = true
                }
                if !open {
                    // Code after break or continue in the same block.
                    continue;
                }
                let result = match op {
                    Inst::Copy(d, x) => (d, self.b.use_var(p.vars[x])),
                    Inst::Calc(d, op, x, y) => {
                        let constant = match plan.slots[y].init {
                            Init::Constant(Number::I(c)) => Some(c),
                            _ => None,
                        };
                        let (x, y) = (self.b.use_var(p.vars[x]), self.b.use_var(p.vars[y]));
                        let x = match plan.slots[d].kind {
                            Kind::Float => self.real(op, x, y),
                            Kind::Int | Kind::Bool => self.integer(op, x, y, constant),
                        };
                        (d, x)
                    }
                    Inst::Next(r) => {
                        let x = self.b.use_var(p.vars[r]);
                        (r, self.b.ins().iadd_imm_s(x, 1))
                    }
                    Inst::Load(d, a, i) => {
                        let i = self.b.use_var(p.vars[i]);
                        let from = self.element(p.arrays[a], i);
                        let kind = ty(plan.slots[d].kind);
                        (d, self.b.ins().load(kind, flags, from, 0))
                    }
                    Inst::Length(d, a) => (d, p.arrays[a][1]),
                    Inst::Math(d, f, x) => {
                        let x = self.float(p, x);
                        (d, self.math(f, x))
                    }
                    Inst::Power(d, x, y) => {
                        let args = [self.float(p, x), self.float(p, y)];
                        let f = power as extern "C" fn(f64, f64) -> f64;
                        (d, self.outside(f as usize, &args))
                    }
                    Inst::Whole(d, x, nearest) => {
                        let mut x = self.b.use_var(p.vars[x]);
                        // So large that they have no fraction, so the limits are the same
                        // before and after rounding. NaN is not between them either.
                        let least = self.b.ins().f64const(-9223372036854775808.0);
                        let most = self.b.ins().f64const(9223372036854775808.0);
                        let least = self.b.ins().fcmp(FloatCC::GreaterThanOrEqual, x, least);
                        let most = self.b.ins().fcmp(FloatCC::LessThan, x, most);
                        let fits = self.b.ins().band(least, most);
                        let bad = self.b.ins().icmp_imm_s(IntCC::Equal, fits, 0);
                        self.fail_if(bad);
                        if nearest {
                            x = self.outside(round as extern "C" fn(f64) -> f64 as usize, &[x])
                        }
                        (d, self.b.ins().fcvt_to_sint_sat(I64, x))
                    }
                    Inst::Random(d, r) => {
                        // The steps of `small::random`.
                        let mix = |body: &mut Self, z: V, by: i64| {
                            let half = body.b.ins().ushr_imm_u(z, by);
                            body.b.ins().bxor(z, half)
                        };
                        let step = self.int(0x9e3779b97f4a7c15_u64 as i64);
                        let state = self.b.use_var(p.vars[r]);
                        let state = self.b.ins().iadd(state, step);
                        self.b.def_var(p.vars[r], state);
                        let mut z = state;
                        for (by, times) in [(30, 0xbf58476d1ce4e5b9_u64), (27, 0x94d049bb133111eb)]
                        {
                            let times = self.int(times as i64);
                            z = mix(self, z, by);
                            z = self.b.ins().imul(z, times)
                        }
                        z = mix(self, z, 31);
                        z = self.b.ins().ushr_imm_u(z, 11);
                        let x = self.b.ins().fcvt_from_sint(F64, z);
                        let all = self.b.ins().f64const(9007199254740992.);
                        (d, self.b.ins().fdiv(x, all))
                    }
                    Inst::Call(d, from, around) => {
                        let Around::Function(own, depth) = p.around else {
                            unreachable!("only functions call themselves")
                        };
                        let mut args: Vec<_> = plan.passed[from..from + plan.parameters()]
                            .iter()
                            .map(|&r| self.b.use_var(p.vars[r]))
                            .collect();
                        args.push(self.b.ins().iadd_imm_s(depth, 1 + around as i64));
                        let call = self.b.ins().call(own, &args);
                        let results = self.b.inst_results(call);
                        let (x, status) = (results[0], results[1]);
                        self.fail_if(status);
                        (d, x)
                    }
                    Inst::Store(a, i, x) => {
                        let (i, x) = (self.b.use_var(p.vars[i]), self.b.use_var(p.vars[x]));
                        let to = self.element(p.arrays[a], i);
                        let old = self.b.ins().load(ty(plan.arrays[a].kind), flags, to, 0);
                        self.b.def_var(p.undo[this][0], to);
                        self.b.def_var(p.undo[this][1], old);
                        self.b.ins().store(flags, x, to, 0);
                        continue;
                    }
                    Inst::Branch {
                        test,
                        a,
                        b,
                        when,
                        to,
                    } => {
                        let kind = plan.slots[a].kind;
                        let (a, b) = (self.b.use_var(p.vars[a]), self.b.use_var(p.vars[b]));
                        let yes = self.compare(kind, test, a, b);
                        let other = self.block();
                        let to = starts[to].unwrap_or(other);
                        let (then, or) = if when { (to, other) } else { (other, to) };
                        self.b.ins().brif(yes, then, &[], or, &[]);
                        self.b.switch_to_block(other);
                        continue;
                    }
                    Inst::Jump(to) => {
                        if let Some(to) = starts[to] {
                            self.b.ins().jump(to, &[]);
                        }
                        open = false;
                        continue;
                    }
                    Inst::Deep(more) => {
                        let Around::Function(_, depth) = p.around else {
                            unreachable!("only functions call themselves")
                        };
                        let deepest = (fast::DEEPEST - more) as i64;
                        let test = IntCC::SignedGreaterThan;
                        let deep = self.b.ins().icmp_imm_s(test, depth, deepest);
                        self.fail_if(deep);
                        continue;
                    }
                    Inst::Stop => {
                        let to = *p.stopped.get_or_insert_with(|| self.block());
                        self.b.ins().jump(to, &[]);
                        open = false;
                        continue;
                    }
                    Inst::Return(x) => {
                        let x = self.b.use_var(p.vars[x]);
                        match p.around {
                            Around::Function(..) => self.answer(x, 0),
                            Around::Loop(registers) => {
                                self.b.ins().store(flags, x, registers, 0);
                                if let Some(r) = plan.random {
                                    let x = self.b.use_var(p.vars[r]);
                                    self.b.ins().store(flags, x, registers, at(r));
                                }
                                self.status(ANSWER)
                            }
                        }
                        open = false;
                        continue;
                    }
                };
                let (d, x) = result;
                self.b.def_var(p.vars[d], x)
            }
            let next = starts[plan.ops.len()].unwrap_or_else(|| self.block());
            if open {
                self.b.ins().jump(next, &[]);
            }
            self.b.switch_to_block(next)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn vm(mode: Mode) -> Vm {
        let vm = Vm::default();
        *vm.jit.borrow_mut() = Jit::new(mode);
        // Only what this file is about.
        vm.jit.borrow_mut().kinds = [true, false];
        vm
    }
    // Everything a program can observe: its error, then its variables bit by bit. And how
    // many loops and functions became machine code.
    fn observe(src: &str, mode: Mode, names: &[&str]) -> (Vec<String>, [usize; 2]) {
        watch(src, mode, HOT_OPERATIONS, names)
    }
    fn watch(src: &str, mode: Mode, limit: u64, names: &[&str]) -> (Vec<String>, [usize; 2]) {
        // Test threads have less stack than the program.
        let deep = std::thread::Builder::new().stack_size(512 << 20);
        std::thread::scope(|s| {
            let all = deep.spawn_scoped(s, || state(src, mode, limit, names));
            all.unwrap().join().unwrap()
        })
    }
    fn state(src: &str, mode: Mode, limit: u64, names: &[&str]) -> (Vec<String>, [usize; 2]) {
        let mut vm = vm(mode);
        vm.jit.borrow_mut().limit = limit;
        let error = vm.execute(src, false).err().unwrap_or_default();
        let mut out = vec![error];
        for n in names {
            out.push(match vm.read(n).map(|b| &b.0) {
                Some(Value::F64(x)) if x.is_nan() => "NaN".into(),
                Some(Value::F64(x)) => format!("{:x}", x.to_bits()),
                Some(Value::Int(x)) => x.to_string(),
                Some(Value::Bool(x)) => x.to_string(),
                Some(Value::Array(b)) => match b.as_ref() {
                    Buffer::Real(v) => {
                        let bits = |x: &f64| if x.is_nan() { 1 } else { x.to_bits() };
                        format!("{:x?}", v.iter().map(bits).collect::<Vec<_>>())
                    }
                    _ => Value::Array(b.clone()).show(),
                },
                _ => "none".into(),
            })
        }
        let compiled = vm.jit.borrow().compiled;
        out.push(vm.rng.to_string());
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
            assert_eq!(none, [0, 0]);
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
            compiled += n[1];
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
        (fast, compiled[0])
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
        for (f, each) in [
            (
                "fn f(n: Int) -> Int {\n if n <= 0 { return 0 }\n return f(n - 1) + 1\n}\n",
                1,
            ),
            // Only one of its calls to itself goes deep.
            (
                "fn f(n: Int) -> Int {\n if n <= 0 { return 0 }\n return f(n - 1) + f(0) + 1\n}\n",
                1,
            ),
            // Another function is called on the way, or at the end.
            (
                "fn f(n: Int) -> Int {\n if n <= 0 { return 0 }\n return h(n - 1) + 1\n}\nfn h(n) { return f(n) }\n",
                2,
            ),
            (
                "fn f(n: Int) -> Int {\n if n <= 0 { return h(n) }\n return f(n - 1) + 1\n}\nfn h(n) { return n }\n",
                1,
            ),
        ] {
            let mut limit = None;
            for n in (9997 / each..10003 / each).chain([0, 1, 2]) {
                let src = format!("{f}z = f({n})");
                let (seen, _) = agree(&src, &["z"]);
                assert!(observe(&src, Mode::Always, &[]).1[1] > 0);
                if !seen[0].is_empty() {
                    assert!(seen[0].contains("call depth exceeded"));
                    limit = limit.or(Some(n))
                }
                // Starting from inside another function leaves less room.
                let outer = format!(
                    "{f}fn g(n: Int) -> Int {{\n var r = 0\n r = f(n)\n return r\n}}\nz = g({n})"
                );
                agree(&outer, &["z"]);
            }
            // The code gets as far as the interpreter, unless it counts a call that did not run.
            let limit = limit.expect("too deep");
            let mut vm = vm(Mode::Always);
            vm.execute(f, false).unwrap();
            let own = vm.functions["f"].clone();
            let plan = ir::Plan::function("f", &own, &[ir::Kind::Int], &vm.functions).unwrap();
            let mut jit = vm.jit.borrow_mut();
            let code = jit.engine.get().and_then(|e| e.function(&plan)).unwrap();
            let most = (0..limit).take_while(|&n| {
                let mut answer = 0;
                // SAFETY: the function has one number, and the engine is still there.
                unsafe { code(&n, 1, &mut answer) == 0 }
            });
            assert_eq!(most.count() as i64, limit, "{f}")
        }
    }
    #[test]
    fn a_nested_loop_is_compiled_once() {
        let src = "var t = 0\nfor k in 0..3000 {\n for i in 0..40 { t = (t + i * k) % 1009 }\n}";
        assert_eq!(agree(src, &["t"]).1, 1);
        // The default waits until the work is worth it.
        let short = src.replace("3000", "30");
        assert_eq!(observe(&short, Mode::Auto, &["t"]).1, [0, 0]);
        let long = src.replace("3000", "30000");
        assert_eq!(observe(&long, Mode::Auto, &["t"]).1, [1, 0]);
    }
    #[test]
    fn a_loop_may_see_other_types_next_time() {
        let src = "fn f(start, step) {\n var a = start\n for i in 0..50 { a = a * step + step }\n return a\n}\nx = f(1, 1)\ny = f(1.0, 0.5)\nz = f(2, 1)\nw = f(1.5, 0.25)";
        // The whole function, again each time the types change.
        let names = ["x", "y", "z", "w"];
        assert_eq!(agree(src, &names).0[0], "");
        assert_eq!(observe(src, Mode::Always, &[]).1, [0, 4]);
        // With an array only the loop.
        let src = src.replace("step) {", "step, xs) {");
        let src = src.replace("1)", "1, [])").replace("5)", "5, [])");
        assert_eq!(agree(&src, &names).0[0], "");
        assert_eq!(observe(&src, Mode::Always, &[]).1, [2, 0]);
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
        assert_eq!(vm.jit.borrow().compiled, [0, 0]);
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
        (fast, compiled[0])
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
            ("if i < x { a = a + 1 }", 1),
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
    #[test]
    fn random_calls_match_the_interpreter() {
        let mut r = Random(0xCA115);
        let (mut failed, mut passed, mut compiled) = (0, 0, 0);
        for _ in 0..2500 {
            let ints = ["a", "b", "p", "3", "50", "xs[b % 40]", "v[a]", "len(v)"];
            let reals = [
                "x", "y", "0.5", "2", "sqrt(x)", "f64(a)", "sin(y)", "abs(b)", "exp(x)", "log(p)",
                "(x + a)",
            ];
            let mut part = |deep| {
                let exit = r.pick(&["return a", "return b"]);
                let body = r.body(&ints[..5], &reals, deep);
                body.replace("continue", exit).replace("break", "return p")
            };
            let (first, second) = (part(1), part(0));
            let src = format!(
                "{LISTS}fn f(p: Int, q) -> Int {{\nvar a = p\nvar b = 2\nvar x = q\nvar y = 1.5\n{first}{second}return a\n}}\n\
                 fn g(p, x: Float64, v) {{\na = v[p % 40]\nb = p\ny = 0.5\nif {} {{ return {} }}\nreturn {}\n}}\n\
                 fn h(a, x) -> Float64 {{\nif a % 3 == 0 {{ return x }} else {{ return x * 0.5 + a }}\n}}\n\
                 var a = 1\nvar b = 0\nvar x = {}\nfor i in 0..{} {{ //\n\
                 a = f(i, x) % 1009\nif g(a, x, xs) || i % 7 == 0 {{ b = b + f(b % 5, x * 0.5) % 7 }}\nx = h(b, x)\n}}",
                r.test(&["a", "b", "p", "3"], &["x", "y"], 1),
                r.test(&["a", "b", "p", "v[p]"], &["x", "y"], 1),
                r.test(&["a", "b", "len(v)"], &["x", "y"], 1),
                r.pick(&["2.5", "0.0", "1e308", "0.0 - 4.0"]),
                35 + r.next(60),
            );
            let (seen, n) = agree_with_statements(&src, &["a", "b", "x"]);
            compiled += n;
            if seen[0].is_empty() {
                passed += 1
            } else {
                failed += 1
            }
        }
        assert!(
            passed > 300 && failed > 300 && compiled > 1500,
            "{passed} {failed} {compiled}"
        );
    }
    #[test]
    fn calls_by_hand() {
        for (functions, body, compiled, message) in [
            ("fn f(p) { return p + 1 }", "a = f(a)", 1, ""),
            // Declared below, two inside each other, and the same one twice.
            (
                "fn f(p) { return g(p) + g(p + 1) }\nfn g(p) { return p % 7 }",
                "a = f(a + i)",
                1,
                "",
            ),
            (
                "fn f(p) { return p > 5 && p < 60 }",
                "if !f(i) { a = a + 1 }",
                1,
                "",
            ),
            ("fn f() { return true }", "if f() { a = a + 1 }", 1, ""),
            // Its names are its own.
            ("fn f(a) { i = a * 2; return i }", "a = f(i) + i", 1, ""),
            (
                "fn f(p) { return a }",
                "a = f(i)",
                0,
                "unknown variable 'a'",
            ),
            ("fn f(p) { p = 1; return p }", "a = f(a)", 0, "immutable"),
            (
                "fn f(p) { return 10 / (50 - p) }",
                "a = f(i)",
                1,
                "division by zero",
            ),
            // The result is not used, but the call can still fail.
            (
                "fn f(p) { return 10 / (50 - p) }",
                "t = f(i)\n a = i",
                1,
                "division by zero",
            ),
            ("fn f(p) { if p > 50 { return p } }", "a = f(i + 60)", 0, ""),
            ("fn f(p) { if p > 50 { return p } }", "a = f(i)", 0, ""),
            (
                "fn f(p) { if p > 50 { return p }\n return 0.5 }",
                "x = f(9)",
                0,
                "",
            ),
            (
                "fn f(p: Float64) { return 1 }",
                "a = f(i)",
                0,
                "expected Float64",
            ),
            (
                "fn f(p) -> Float64 { return p }",
                "a = f(i)",
                0,
                "expected Float64",
            ),
            (
                "fn f(p) { return p }",
                "a = f(i, i)",
                0,
                "expects 1 arguments",
            ),
            ("fn f(p) { return len(p) }", "a = a + f(xs)", 1, ""),
            (
                "fn f(p: Array<Int>, k) { return p[k] % 9 }",
                "a = a + f(xs, i)",
                1,
                "index out of bounds",
            ),
            ("fn f(p) { p = 2; return 1 }", "a = f(xs)", 0, "immutable"),
            (
                "fn f(p) { print(\"\"); return p }",
                "if i == 1 { a = f(a) }",
                0,
                "",
            ),
            // Numbers of both kinds together.
            ("", "x = x + i * 0.5\n if x > a { a = a + 1 }", 1, ""),
            ("", "x = sqrt(i) + abs(0 - i) + pow(x, 0.5)", 1, ""),
            ("", "a = a + int(x) + round(i * 0.5)\n x = x + 0.25", 1, ""),
            ("", "x = x * 1e30\n a = int(x)", 1, "integer overflow"),
            (
                "",
                "x = log(50 - i)\n a = round(x)",
                1,
                "expected a finite number",
            ),
            ("", "x = x + random()", 1, ""),
            ("", "x = sqrt(0 - i) + f64(i)", 1, ""),
            ("", "x = sqrt(true)", 0, "expected number"),
        ] {
            let src = format!(
                "{LISTS}{functions}\nvar a = 1\nvar x = 1.75\nfor i in 0..70 {{ //\n {body}\n}}"
            );
            let (seen, n) = agree_with_statements(&src, &["a", "x"]);
            assert_eq!(n, compiled, "{functions} {body} {seen:?}");
            assert!(seen[0].contains(message), "{functions} {body} {seen:?}");
        }
    }
    #[test]
    fn calls_stop_at_the_same_depth() {
        // d calls itself down to a loop whose body needs two more calls.
        for n in 122..130 {
            let src = format!(
                "fn f(p) {{ return g(p) + 1 }}\nfn g(p) {{ return p % 5 }}\nfn d(n, x) {{\n if n > 0 {{ return d(n - 1, x) }}\n var a = 0\n for i in 0..40 {{ //\n a = f(a)\n }}\n return a\n}}\nz = d({n}, [1])"
            );
            let (seen, compiled) = agree_with_statements(&src, &["z"]);
            assert_eq!(compiled == 1, seen[0].is_empty(), "{n} {seen:?}");
            // All of it is one function when every argument is a number.
            let src = src.replace("[1]", "1");
            assert_eq!(agree_with_statements(&src, &["z"]).0, seen);
        }
    }
    #[test]
    fn calls_that_double_each_time_are_left_alone() {
        let mut src = "fn f0(p) { if p < 0 { return 0 }\n return p % 3 }\n".to_string();
        for k in 1..15 {
            let j = k - 1;
            src += &format!("fn f{k}(p) {{ return f{j}(p) + f{j}(p + 1) }}\n");
        }
        src += "var a = 0\nfor i in 0..40 { //\n if i > 38 { a = f14(i) }\n}";
        assert_eq!(agree_with_statements(&src, &["a"]).1, 0);
    }
    #[test]
    fn random_stores_match_the_interpreter() {
        let mut r = Random(0x5704E);
        let (mut failed, mut passed, mut compiled) = (0, 0, 0);
        for _ in 0..2500 {
            let ints = ["a", "b", "3", "1", "xs[b % 40]", "len(ys)", "zs[2]"];
            let reals = ["x", "y", "0.5", "ys[b % 45]", "ys[3]"];
            let mut store = || {
                let at = r.pick(&["a % 40", "b % 40", "a", "3", "b % 41", "b % 3"]);
                let line = match r.next(3) {
                    0 => format!("ys = set_at(ys, {at}, {})\n", r.expr(&reals, 1)),
                    _ => format!("xs = set_at(xs, {at}, {} % 1009)\n", r.expr(&ints, 1)),
                };
                match r.next(3) {
                    0 => format!("if {} {{ {line} }}\n", r.test(&ints, &reals, 1)),
                    _ => line,
                }
            };
            let stores = [store(), store(), store()];
            let head = r.pick(&["i in 0..40", "i in 0..300", "z in xs", "i in 5..45"]);
            let a = if head == "z in xs" { "z % 40" } else { "i" };
            let src = format!(
                "{LISTS}xs = set_at(xs, 33, 12)\nzs = xs\nvar a = 1\nvar b = 2\nvar x = 2.5\nvar y = 1.5\n\
                 for {head} {{ //\na = {a}\n{}{}{}{}}}",
                stores[0],
                r.body(&ints, &reals, 1),
                stores[1],
                stores[2]
            );
            let (seen, n) = agree_with_statements(&src, &["a", "b", "x", "y", "xs", "ys", "zs"]);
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
    fn stores_by_hand() {
        for (code, compiled, message) in [
            ("for i in 0..40 { //\n xs = set_at(xs, i, i)\n}", 1, ""),
            // The same element twice in the round that fails.
            (
                "for i in 0..40 { //\n xs = set_at(xs, 3, i)\n xs = set_at(xs, 3, xs[3] * 2)\n a = i\n b = 10 / (35 - i)\n}",
                1,
                "division by zero",
            ),
            (
                "for i in 0..41 { //\n a = a + 1\n xs = set_at(xs, i, a)\n}",
                1,
                "index out of bounds",
            ),
            (
                "for i in 0..40 { //\n ys = set_at(ys, 0 - i, 1.5)\n}",
                1,
                "index out of bounds",
            ),
            // Goes through the old array.
            (
                "for x in xs { //\n xs = set_at(xs, 5, 77)\n if x == 77 { b = b + 1 }\n}",
                1,
                "",
            ),
            (
                "while a < 900 { //\n a = a + 1\n xs = set_at(xs, a % 40, a)\n b = b + 10 / (800 - a)\n}",
                1,
                "division by zero",
            ),
            // Another type of element, and an array that cannot change.
            ("for i in 0..40 { //\n xs = set_at(xs, i, 0.5)\n}", 0, ""),
            ("for i in 0..40 { //\n ys = set_at(ys, i, 1)\n}", 0, ""),
            (
                "for i in 0..40 { //\n zs = set_at(zs, i, 1)\n}",
                0,
                "immutable",
            ),
            ("for i in 0..40 { //\n xs = set_at(ys, i, 1.5)\n}", 0, ""),
            ("for i in 0..40 { //\n xs = set_at(xs, i, true)\n}", 0, ""),
            (
                "for i in 0..40 { //\n xs = set_at(xs, i)\n}",
                0,
                "invalid arguments",
            ),
        ] {
            let src = format!("{LISTS}zs = xs\nvar a = 1\nvar b = 0\n{code}");
            let (seen, n) = agree_with_statements(&src, &["a", "b", "xs", "ys", "zs"]);
            assert_eq!(n, compiled, "{code} {seen:?}");
            assert!(seen[0].contains(message), "{code} {seen:?}");
            assert!(!message.is_empty() || seen[0].is_empty(), "{code} {seen:?}");
        }
        // In a function, where the array has a type and another name.
        let src = format!(
            "{LISTS}fn f(v: Array<Int>) -> Array<Int> {{\n var out: Array<Int> = v\n for i in 0..40 {{ //\n out = set_at(out, 39 - i, v[i])\n }}\n return out\n}}\nr = f(xs)\nq = f(r)"
        );
        let (seen, n) = agree_with_statements(&src, &["xs", "r", "q"]);
        assert!(
            n == 1 && seen[1] == seen[3] && seen[1] != seen[2],
            "{n} {seen:?}"
        );
    }
    /// What a random body with loops inside may use.
    #[derive(Clone)]
    struct Scope {
        ints: Vec<String>,
        reals: Vec<String>,
        /// What `return` may give, in a function.
        answers: Vec<String>,
        arrays: bool,
        inside: bool,
    }
    impl Scope {
        fn new(ints: &[&str], reals: &[&str]) -> Self {
            let all = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
            Self {
                ints: all(ints),
                reals: all(reals),
                answers: vec![],
                arrays: false,
                inside: false,
            }
        }
    }
    impl Random {
        fn int(&mut self, of: &Scope) -> String {
            let all: Vec<_> = of.ints.iter().map(String::as_str).collect();
            self.expr(&all, 1)
        }
        fn real(&mut self, of: &Scope) -> String {
            let all: Vec<_> = of.reals.iter().map(String::as_str).collect();
            self.expr(&all, 1)
        }
        fn truth(&mut self, of: &Scope) -> String {
            if self.next(4) == 0 {
                return self
                    .pick(&["p", "!p", "p == true", "p != (a > b)", "p && a > 5"])
                    .into();
            }
            let [ints, reals] =
                [&of.ints, &of.reals].map(|v| v.iter().map(String::as_str).collect::<Vec<_>>());
            self.test(&ints, &reals, 1)
        }
        /// Statements with loops inside loops. `made` gives new names.
        fn nest(&mut self, of: &Scope, deep: usize, made: &mut usize) -> String {
            let mut out = String::new();
            for _ in 0..1 + self.next(3) {
                *made += 1;
                let k = *made;
                let mut inner = of.clone();
                inner.inside = true;
                out += &match self.next(if deep == 0 { 9 } else { 14 }) {
                    0 | 1 => format!("a = {} % 1009\n", self.int(of)),
                    2 => format!("b = ({} % 97 + 97) % 97\n", self.int(of)),
                    3 => format!("x = {}\n", self.real(of)),
                    4 => format!("p = {}\n", self.truth(of)),
                    5 => format!("t{k} = {}\ny = t{k}\n", self.real(of)),
                    6 => format!(
                        "if {} {{\n{}}} else {{\n{}}}\n",
                        self.truth(of),
                        self.nest(of, 0, made),
                        self.nest(of, 0, made)
                    ),
                    7 if of.inside => {
                        let exit = self.pick(&["continue", "break"]);
                        format!("if {} {{ {exit} }}\n", self.truth(of))
                    }
                    8 if !of.answers.is_empty() => {
                        let x = of.answers[self.next(of.answers.len())].clone();
                        format!("if {} {{ return {x} }}\n", self.truth(of))
                    }
                    7 | 8 => String::new(),
                    11 | 12 => {
                        let most = self.pick(&["3", "b % 6", "a % 4"]);
                        let more = self.truth(of);
                        let body = self.nest(&inner, deep - 1, made);
                        format!(
                            "var w{k} = 0\nwhile w{k} < {most} && ({more}) {{\nw{k} = w{k} + 1\n{body}}}\n"
                        )
                    }
                    n => {
                        // Loops may share a name, also with a variable around them.
                        let own = format!("j{k}");
                        let name = self
                            .pick(&[own.as_str(), &own, &own, "j", "j", "y"])
                            .to_string();
                        let over = if n == 13 && of.arrays {
                            inner.reals.push(name.clone());
                            self.pick(&["ys", "ys", "xs"]).into()
                        } else {
                            inner.ints.push(name.clone());
                            format!(
                                "{}..{}",
                                self.pick(&["0", "0", "1", "b % 3", "(0 - 2)"]),
                                self.pick(&["4", "2", "b % 6", "a % 5", "(0 - 1)"])
                            )
                        };
                        let body = self.nest(&inner, deep - 1, made);
                        format!("for {name} in {over} {{\n{body}}}\n")
                    }
                }
            }
            out
        }
    }
    // The interpreter alone, with plans, with machine code at once, and with machine code
    // that comes in the middle of the work.
    fn all_agree(src: &str, names: &[&str]) -> (Vec<String>, [usize; 2]) {
        let slow = observe(src, Mode::Plain, names);
        assert_eq!(slow.1, [0, 0]);
        assert_eq!(slow.0, observe(src, Mode::Off, names).0, "plan\n{src}");
        let fast = observe(src, Mode::Always, names);
        assert_eq!(slow.0, fast.0, "machine code\n{src}");
        for limit in [40, 700] {
            let (seen, _) = watch(src, Mode::Auto, limit, names);
            assert_eq!(slow.0, seen, "after {limit}\n{src}");
        }
        fast
    }
    const NUMBERS: &str = "var a = 1\nvar b = 2\nvar x = 2.5\nvar y = 1.5\nvar p = true\n";
    const SHORT: &str = "xs = [3, 1, 4, 1, 5]\nys = [0.5, 1.5, 0.0, 2.5, 1e300]\n";
    #[test]
    fn random_loops_inside_loops_match_the_interpreter() {
        let mut r = Random(0x1005);
        let (mut failed, mut passed, mut compiled) = (0, 0, 0);
        for _ in 0..1500 {
            let mut of = Scope::new(
                &["a", "b", "1", "3", "i", "xs[b % 5]", "len(xs)", "(0 - 2)"],
                &["x", "y", "0.5", "1.25", "ys[b % 5]", "f64(a)"],
            );
            of.arrays = true;
            of.inside = true;
            if r.next(4) == 0 {
                of.reals.push("random()".into());
                of.ints.push("int(random() * 9)".into())
            }
            let body = r.nest(&of, 2, &mut 0);
            let head = r.pick(&["for i in 0..40", "for i in 0..90", "for i in xs"]);
            let src = if head == "for i in xs" {
                // Often enough to be looked at.
                format!("{SHORT}{NUMBERS}seed(5)\nfor k in 0..9 {{ 0\n{head} {{\n{body}}}\n}}")
            } else {
                format!("{SHORT}{NUMBERS}seed(5)\n{head} {{\n{body}}}")
            };
            let (seen, n) = all_agree(&src, &["a", "b", "x", "y", "p"]);
            compiled += n[0].min(1);
            if seen[0].is_empty() {
                passed += 1
            } else {
                failed += 1
            }
        }
        assert!(
            passed > 300 && failed > 100 && compiled > 1000,
            "{passed} {failed} {compiled}"
        );
    }
    #[test]
    fn random_functions_with_loops_match_the_interpreter() {
        let mut r = Random(0xF00D);
        let (mut failed, mut passed, mut compiled) = (0, 0, [0, 0]);
        for _ in 0..1500 {
            let mut of = Scope::new(
                &["a", "b", "1", "3", "i", "(0 - 2)"],
                &["x", "y", "0.5", "1.25", "sqrt(b)"],
            );
            of.arrays = r.next(3) == 0;
            if of.arrays {
                of.ints.push("xs[b % 5]".into())
            }
            if r.next(5) == 0 {
                of.reals.push("random()".into())
            }
            let (answers, first) = match r.next(3) {
                0 => (["a", "b", "a * b - i"], "0"),
                1 => (["x", "y", "0.25"], "0.5"),
                _ => (["p", "a > b", "true"], "false"),
            };
            of.answers = answers.map(String::from).to_vec();
            let body = r.nest(&of, 2, &mut 0);
            let more = r.nest(&of, 1, &mut 50);
            let arrays = if of.arrays { SHORT } else { "" };
            let last = of.answers[r.next(3)].clone();
            // With the 0 the function is called, without it the loop has a copy of it.
            let called = r.pick(&["", "0\n"]);
            let src = format!(
                "fn f(i: Int, x0) {{\n{arrays}{}{body}{more}return {last}\n}}\nseed(3)\nvar r = {first}\nvar n = 0\nfor k in 0..45 {{\n{called}r = f(k - 3, 0.5)\nn = n + 1\n}}\ns = f(7, 2.5)",
                NUMBERS
                    .replace("a = 1", "a = i")
                    .replace("x = 2.5", "x = x0")
            );
            let (seen, n) = all_agree(&src, &["r", "n", "s"]);
            compiled[0] += n[0].min(1);
            compiled[1] += n[1];
            if seen[0].is_empty() {
                passed += 1
            } else {
                failed += 1
            }
        }
        assert!(
            passed > 300 && failed > 100 && compiled.iter().all(|&n| n > 400),
            "{passed} {failed} {compiled:?}"
        );
    }
    #[test]
    fn random_recursion_matches_the_interpreter() {
        let mut r = Random(0x2EC);
        let (mut failed, mut passed, mut compiled) = (0, 0, 0);
        for _ in 0..1500 {
            // One call in each call may go deep, and two only a few steps.
            let (calls, n) = if r.next(2) == 0 {
                (
                    1,
                    r.pick(&["5", "60", "63", "64", "65", "126", "127", "128", "129"]),
                )
            } else {
                (2, r.pick(&["3", "7", "10"]))
            };
            let kind = r.next(3);
            let k = ["k + 1", "k * 0.5 + 1.0", "!k"][kind];
            let plain = [
                ["n", "n - k", "k % 7"],
                ["k", "k + n", "0.5"],
                ["k", "n > 5", "!k"],
            ][kind];
            let call = |r: &mut Random| {
                // Some go through another function, which counts too.
                let f = r.pick(&["f", "f", "g"]);
                format!("{f}(n - {}, {k})", 1 + r.next(2))
            };
            let (one, two) = (call(&mut r), call(&mut r));
            let step = match (kind, calls) {
                (0, 1) => format!("{} + {one}", r.pick(&plain)),
                (0, _) => format!("{one} % 1009 - {two}"),
                (1, 1) => format!("{one} * {}", r.pick(&plain)),
                (1, _) => format!("{one} / 2.0 + {two}"),
                (_, 1) => format!("{} != {one}", r.pick(&plain)),
                _ => format!("{one} && !{two}"),
            };
            let end = match r.next(4) {
                0 => "10 / (n - n)".to_string(),
                _ => r.pick(&plain).to_string(),
            };
            let start = ["1", "1.5", "true"][kind];
            let src = format!(
                "fn f(n: Int, k) {{\n if n <= {} {{ return {end} }}\n return {step}\n}}\nfn g(n, k) {{ return f(n, k) }}\nfn h(n, k) {{ return g(n, k) }}\nz = f({n}, {start})\nw = h({n}, {start})",
                r.next(3)
            );
            let (seen, n) = all_agree(&src, &["z", "w"]);
            compiled += n[1];
            if seen[0].is_empty() {
                passed += 1
            } else {
                failed += 1
            }
        }
        assert!(
            passed > 300 && failed > 300 && compiled > 1500,
            "{passed} {failed} {compiled}"
        );
    }
    #[test]
    fn loops_inside_by_hand() {
        for (code, compiled) in [
            // The last value of the counter does not leave the loop.
            ("for i in 0..40 { for j in 0..i { a = a + j } }", 1),
            (
                "for i in 0..40 { for j in i..9223372036854775807 { if j > i + 3 { break }\n a = a + 1 } }",
                1,
            ),
            // The end is read once.
            (
                "for i in 0..40 { b = 3\n for j in 0..b { b = b + 1\n a = a + b } }",
                1,
            ),
            // The inner name hides the outer one, and then it is back.
            (
                "for i in 0..40 { for i in 5..7 { a = a + i }\n a = a + i }",
                1,
            ),
            (
                "for i in 0..40 { for a in 5..7 { b = b + a }\n a = a + 1 }",
                1,
            ),
            // `break` and `continue` mean the nearest loop.
            (
                "for i in 0..40 { while true { if a % 7 == 0 { a = a + 1\n break }\n a = a + 1 }\n if i == 30 { break } }",
                1,
            ),
            (
                "for i in 0..40 { for j in 0..9 { if j % 2 == 0 { continue }\n a = a + j }\n if i > 20 { continue }\n b = b + 1 }",
                1,
            ),
            // An array is not written inside, or while a loop goes through it. Then only the
            // loop inside is compiled.
            (
                "for i in 0..40 { for j in 0..5 { xs = set_at(xs, j, i) } }",
                1,
            ),
            (
                "for i in 0..40 { for v in xs { a = a + v }\n xs = set_at(xs, i % 5, i) }",
                1,
            ),
            (
                "for i in 0..40 { for j in 0..5 { a = a + xs[j] }\n xs = set_at(xs, i % 5, i) }",
                1,
            ),
            // Names of a round end with it.
            (
                "for i in 0..40 { for j in 0..3 { t = j\n var u = t\n u = u + 1\n a = a + u }\n t = i\n a = a + t }",
                1,
            ),
            // More instructions than any limit in a single round.
            (
                "for i in 0..33 { for j in 0..2000 { a = (a * 3 + j) % 1009 } }",
                1,
            ),
            // The loop inside is the first one with enough rounds.
            (
                "var n = 0\nwhile n < 35 { n = n + 1\n var m = 0\n while m < n { m = m + 1\n a = a + m * n } }",
                2,
            ),
        ] {
            let src = format!("var xs = [3, 1, 4, 1, 5]\n{NUMBERS}{code}");
            let (seen, n) = all_agree(&src, &["a", "b", "xs"]);
            assert_eq!((seen[0].as_str(), n[0]), ("", compiled), "{code}");
        }
    }
    #[test]
    fn an_error_far_inside_is_found_again() {
        // The error is in one of many million rounds. The interpreter alone would need
        // minutes for them.
        let src = "var a = 0\nfor i in 0..40000 {\n for j in 0..500 {\n  a = (a + j) % 1009\n  if i == 39000 && j == 77 { a = a / (j - 77) }\n }\n}";
        let start = std::time::Instant::now();
        let (seen, _) = observe(src, Mode::Auto, &[]);
        assert!(seen[0].contains("line 5") && seen[0].contains("division by zero"));
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
