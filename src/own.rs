// The maker of machine code that is written in Tai, in the folder `code`. Cranelift is what
// counts; `TAI_CODE=tai` asks for this one. Both get the same functions, at `Engine::fill`.
use super::*;
use cranelift_codegen::{
    binemit::Reloc,
    ir::{
        Block, BlockArg, ExternalName, Function as Body, Inst, InstructionData as Data, Opcode,
        Type, Value as V,
        condcodes::{FloatCC, IntCC},
        types::{F64, I8, I32, I64},
    },
};
use cranelift_module::{FuncId, ModuleReloc, ModuleRelocTarget};
use std::{
    cell::Cell,
    sync::{
        Mutex, OnceLock,
        mpsc::{Receiver, Sender, channel},
    },
};

const FILES: [(&str, &str); 4] = [
    ("arm64.tai", include_str!("../code/arm64.tai")),
    ("body.tai", include_str!("../code/body.tai")),
    ("place.tai", include_str!("../code/place.tai")),
    ("make.tai", include_str!("../code/make.tai")),
];
thread_local! {
    /// On the thread of the maker itself, where Cranelift makes the code.
    static MAKER: Cell<bool> = const { Cell::new(false) };
}
pub fn wanted() -> bool {
    cfg!(all(target_arch = "aarch64", unix))
        && !MAKER.get()
        && std::env::var("TAI_CODE").is_ok_and(|x| x == "tai")
}
/// The code of a function.
pub struct Made {
    pub bytes: Vec<u8>,
    pub calls: Vec<ModuleReloc>,
    /// The bytes of its frame.
    pub frame: usize,
}
/// Numbers of the types, which are also those of `memory_base` in Tai.
fn ty(t: Type) -> R<i64> {
    match t {
        I8 => Ok(0),
        I32 => Ok(2),
        I64 => Ok(3),
        F64 => Ok(4),
        t => Err(format!("the type {t} is not known")),
    }
}
/// A comparison as the CPU numbers it.
fn integers(c: IntCC) -> i64 {
    match c {
        IntCC::Equal => 0,
        IntCC::NotEqual => 1,
        IntCC::UnsignedGreaterThanOrEqual => 2,
        IntCC::UnsignedLessThan => 3,
        IntCC::UnsignedGreaterThan => 8,
        IntCC::UnsignedLessThanOrEqual => 9,
        IntCC::SignedGreaterThanOrEqual => 10,
        IntCC::SignedLessThan => 11,
        IntCC::SignedGreaterThan => 12,
        IntCC::SignedLessThanOrEqual => 13,
    }
}
fn floats(c: FloatCC) -> R<i64> {
    // With NaN all of these are false, except NotEqual.
    Ok(match c {
        FloatCC::Equal => 0,
        FloatCC::NotEqual => 1,
        FloatCC::LessThan => 4,
        FloatCC::LessThanOrEqual => 9,
        FloatCC::GreaterThan => 12,
        FloatCC::GreaterThanOrEqual => 10,
        c => return Err(format!("the comparison {c} is not known")),
    })
}
/// The numbers of the instructions, as in `code/body.tai`.
fn number(op: Opcode) -> R<i64> {
    Ok(match op {
        Opcode::Iconst => 1,
        Opcode::F64const => 2,
        Opcode::Iadd => 3,
        Opcode::Isub => 4,
        Opcode::Imul => 5,
        Opcode::Smulhi => 6,
        Opcode::Sdiv => 7,
        Opcode::Srem => 8,
        Opcode::Band => 9,
        Opcode::Bor => 10,
        Opcode::Bxor => 11,
        Opcode::Ishl => 12,
        Opcode::Ushr => 13,
        Opcode::Sshr => 14,
        Opcode::Icmp => 15,
        Opcode::Fcmp => 16,
        Opcode::Select => 17,
        Opcode::Load | Opcode::Uload8 => 18,
        Opcode::Store | Opcode::Istore8 => 19,
        Opcode::AtomicLoad => 20,
        Opcode::StackAddr => 21,
        Opcode::Bitcast => 22,
        Opcode::Fadd => 23,
        Opcode::Fsub => 24,
        Opcode::Fmul => 25,
        Opcode::Fdiv => 26,
        Opcode::Sqrt => 27,
        Opcode::Fabs => 28,
        Opcode::FcvtFromSint => 29,
        Opcode::FcvtToSintSat => 30,
        Opcode::SaddOverflow => 31,
        Opcode::SsubOverflow => 32,
        Opcode::SmulOverflow => 33,
        Opcode::Ireduce => 34,
        Opcode::Uextend => 35,
        Opcode::Call => 36,
        Opcode::CallIndirect => 37,
        Opcode::Jump => 38,
        Opcode::Brif => 39,
        Opcode::Return => 40,
        Opcode::Trap => 41,
        op => return Err(format!("the instruction {op} is not known")),
    })
}
/// A function as lists of numbers. `code/body.tai` says what is in them.
#[derive(Default)]
struct Flat {
    /// The type of each value. They are numbered in the order in which they get one.
    types: Vec<i64>,
    /// First instruction, the one after the last, first parameter, count of them, whether
    /// it seldom runs.
    blocks: Vec<i64>,
    insts: Vec<i64>,
    pool: Vec<i64>,
    names: HashMap<V, i64>,
    places: HashMap<Block, i64>,
}
impl Flat {
    fn new(f: &Body) -> R<(Self, i64)> {
        let mut out = Self::default();
        let mut slots = vec![];
        let mut room = 0;
        for slot in f.sized_stack_slots.values() {
            slots.push(room);
            room += i64::from(slot.size.next_multiple_of(16));
        }
        let layout = || f.layout.blocks();
        for b in layout() {
            out.places.insert(b, out.places.len() as i64);
            let insts = f.layout.block_insts(b);
            let values = insts.flat_map(|i| f.dfg.inst_results(i));
            for &v in f.dfg.block_params(b).iter().chain(values) {
                out.names.insert(v, out.types.len() as i64);
                out.types.push(ty(f.dfg.value_type(v))?)
            }
        }
        for b in layout() {
            let first = out.insts.len() as i64 / 8;
            for i in f.layout.block_insts(b) {
                let one = out.inst(f, i, &slots)?;
                out.insts.extend(one)
            }
            let params = f.dfg.block_params(b);
            let param = params.first().map_or(0, |v| out.names[v]);
            let last = out.insts.len() as i64 / 8;
            let cold = i64::from(f.layout.is_cold(b));
            out.blocks
                .extend([first, last, param, params.len() as i64, cold])
        }
        Ok((out, room))
    }
    fn value(&self, f: &Body, v: V) -> R<i64> {
        let v = f.dfg.resolve_aliases(v);
        self.names
            .get(&v)
            .copied()
            .ok_or(format!("{v} has no place"))
    }
    /// The number of the instruction, a type, the first result, three values, a number, and
    /// where more is in the pool.
    fn inst(&mut self, f: &Body, i: Inst, slots: &[i64]) -> R<[i64; 8]> {
        let data = &f.dfg.insts[i];
        let op = data.opcode();
        let results = f.dfg.inst_results(i);
        let args = f.dfg.inst_args(i);
        let mut out = [number(op)?, 3, -1, -1, -1, -1, 0, -1];
        if let Some(&v) = results.first() {
            out[1] = ty(f.dfg.value_type(v))?;
            out[2] = self.names[&v]
        }
        let wide = matches!(
            op,
            Opcode::Iadd
                | Opcode::Isub
                | Opcode::Imul
                | Opcode::Smulhi
                | Opcode::Sdiv
                | Opcode::Srem
                | Opcode::Ishl
                | Opcode::Ushr
                | Opcode::Sshr
                | Opcode::SaddOverflow
                | Opcode::SsubOverflow
                | Opcode::SmulOverflow
        );
        if wide && out[1] != 3 {
            return Err(format!("{op} of {} is not known", f.dfg.ctrl_typevar(i)));
        }
        let is_list = matches!(op, Opcode::Call | Opcode::CallIndirect | Opcode::Return);
        if is_list {
            out[7] = self.pool.len() as i64;
            let all = &args[usize::from(op == Opcode::CallIndirect)..];
            self.pool.push(all.len() as i64);
            for &v in all {
                let v = self.value(f, v)?;
                self.pool.push(v)
            }
            self.pool.push(results.len() as i64)
        }
        if !is_list || op == Opcode::CallIndirect {
            let count = if is_list { 1 } else { 3 };
            for (to, &v) in out[3..6].iter_mut().zip(&args[..count.min(args.len())]) {
                *to = self.value(f, v)?
            }
        }
        match data {
            Data::UnaryImm { imm, .. } => {
                out[6] = match f.dfg.value_type(results[0]) {
                    I8 => imm.bits() & 0xff,
                    I32 => imm.bits() & 0xffff_ffff,
                    _ => imm.bits(),
                }
            }
            Data::UnaryIeee64 { imm, .. } => out[6] = imm.bits() as i64,
            Data::IntCompare { cond, .. } => out[6] = integers(*cond),
            Data::FloatCompare { cond, .. } => out[6] = floats(*cond)?,
            Data::Load { offset, .. } => {
                out[6] = i64::from(i32::from(*offset));
                if op == Opcode::Uload8 {
                    out[1] = 0
                }
            }
            Data::Store { offset, .. } => {
                out[6] = i64::from(i32::from(*offset));
                out[1] = match op {
                    Opcode::Istore8 => 0,
                    _ => ty(f.dfg.value_type(args[0]))?,
                }
            }
            Data::StackAddr {
                stack_slot, offset, ..
            } => out[6] = slots[stack_slot.as_u32() as usize] + i64::from(i32::from(*offset)),
            Data::Call { func_ref, .. } => out[6] = i64::from(func_ref.as_u32()),
            Data::Jump { .. } | Data::Brif { .. } => {
                out[7] = self.pool.len() as i64;
                for to in data.branch_destination(&f.dfg.jump_tables, &f.dfg.exception_tables) {
                    let pool = &f.dfg.value_lists;
                    let (place, count) = (self.places[&to.block(pool)], to.len(pool) as i64);
                    self.pool.extend([place, count]);
                    for x in to.args(pool) {
                        let BlockArg::Value(v) = x else {
                            return Err("a jump gives something that is no value".into());
                        };
                        let v = self.value(f, v)?;
                        self.pool.push(v)
                    }
                }
            }
            _ => {}
        }
        Ok(out)
    }
}
/// Types, blocks, instructions, pool, and the room for places in the stack.
type Job = ([Vec<i64>; 4], i64);
/// Words, calls and the bytes of the frame.
struct Done([Vec<i64>; 2], usize);

/// The maker has a thread, so its values are never among those of a program.
fn ask(lists: [Vec<i64>; 4], room: i64) -> R<Done> {
    type Ways = (Sender<Job>, Receiver<R<Done>>);
    static MAKER: OnceLock<Mutex<Option<Ways>>> = OnceLock::new();
    let gone = || "the maker in Tai has ended".to_owned();
    let mut maker = MAKER
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| gone())?;
    if maker.is_none() {
        // One way back for all answers. With one for each, the maker could give back its memory
        // after the answer, while tests count.
        let (jobs, all) = channel();
        let (answer, answers) = channel();
        let thread = std::thread::Builder::new().stack_size(64 << 20);
        thread
            .spawn(|| work(all, answer))
            .map_err(|e| e.to_string())?;
        *maker = Some((jobs, answers))
    }
    let (jobs, answers) = maker.as_ref().expect("it is there");
    jobs.send((lists, room)).map_err(|_| gone())?;
    answers.recv().map_err(|_| gone())?
}
fn work(all: Receiver<Job>, answer: Sender<R<Done>>) {
    MAKER.set(true);
    // Making machine code of the maker itself takes as long as making this many instructions
    // without it, about a quarter of a second. Most programs are far smaller.
    const WORTH: usize = 8000;
    #[cfg(not(any(test, debug_assertions)))]
    let mut slow = true;
    // Programs that tests start are over too soon to gain from it.
    #[cfg(any(test, debug_assertions))]
    let mut slow = cfg!(not(test)) || std::env::var_os("TAI_JIT").is_none();
    let mut vm = open(slow);
    let mut made = 0;
    for (lists, room) in all {
        made += lists[2].len() / 8;
        if slow && made > WORTH && cfg!(not(debug_assertions)) {
            slow = false;
            vm = open(slow)
        }
        let done = match &mut vm {
            Ok(vm) => run(vm, lists, room),
            Err(e) => Err(e.clone()),
        };
        // Nobody waits any more if the program ended.
        let _ = answer.send(done);
    }
}
fn open(slow: bool) -> R<Vm> {
    let files = FILES.map(|(name, src)| (name.to_owned(), src.to_owned()));
    let block = embed::block(&files)?;
    check::program(&block)?;
    let mut vm = Vm::default();
    if slow {
        vm.jit = jit::Jit::new(jit::Mode::Off).into()
    }
    vm.program(&block, false)?;
    Ok(vm)
}
fn wrong() -> String {
    "the maker in Tai gave something else".into()
}
fn run(vm: &mut Vm, lists: [Vec<i64>; 4], room: i64) -> R<Done> {
    let lists = lists.map(|x| Value::Array(Rc::new(Buffer::Int(x))));
    let args: Vec<_> = lists.into_iter().chain([Value::Int(room)]).collect();
    let Value::Struct(done) = vm.call_values(&Word::from("make_code"), &args)? else {
        return Err(wrong());
    };
    match done.get("error") {
        Some(Value::String(e)) if e.is_empty() => {}
        Some(Value::String(e)) => return Err(e.to_string()),
        _ => return Err(wrong()),
    }
    let numbers = |key: &str| {
        let Some(Value::Array(all)) = done.get(key) else {
            return Err(wrong());
        };
        let one = |x: Value| match x {
            Value::Int(x) => Ok(x),
            _ => Err(wrong()),
        };
        all.iter().map(one).collect::<R<Vec<_>>>()
    };
    let frame = match done.get("frame") {
        Some(Value::Int(x)) => usize::try_from(*x).map_err(|_| wrong())?,
        _ => return Err(wrong()),
    };
    Ok(Done([numbers("words")?, numbers("calls")?], frame))
}
/// Makes the code of a function. An error says what this maker cannot do.
pub fn make(f: &Body) -> R<Made> {
    #[cfg(test)]
    return hot::tests::memory::exchanged(
        || made(f),
        |x| match x {
            Ok(x) => 1 + isize::from(!x.calls.is_empty()),
            Err(_) => 1,
        },
    );
    #[cfg(not(test))]
    made(f)
}
fn made(f: &Body) -> R<Made> {
    let (flat, room) = Flat::new(f)?;
    let lists = [flat.types, flat.blocks, flat.insts, flat.pool];
    let Done([words, places], frame) = ask(lists, room)?;
    let mut bytes = vec![];
    for x in words {
        bytes.extend(u32::try_from(x).map_err(|_| wrong())?.to_le_bytes())
    }
    let mut calls = vec![];
    for pair in places.as_chunks::<2>().0 {
        let at = u32::try_from(pair[0]).map_err(|_| wrong())?;
        let f_ref = u32::try_from(pair[1]).map_err(|_| wrong())?;
        let known = f.dfg.ext_funcs.iter().find(|x| x.0.as_u32() == f_ref);
        let ExternalName::User(name) = known.ok_or_else(wrong)?.1.name else {
            return Err("only functions of the program can be called by name".into());
        };
        let name = &f.params.user_named_funcs()[name];
        calls.push(ModuleReloc {
            offset: at * 4,
            kind: Reloc::Arm64Call,
            name: ModuleRelocTarget::from(FuncId::from_u32(name.index)),
            addend: 0,
        })
    }
    Ok(Made {
        bytes,
        calls,
        frame,
    })
}
