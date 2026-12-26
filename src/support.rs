// What machine code calls for work that is not worth writing out: anything that allocates,
// compares text, fails or runs the interpreter. Every function here does what the
// interpreter does in the same place, with the same words when it fails.
//
// Addresses of values come from code that keeps them alive during the call. `*const Value`
// is only looked at. `*mut Value` is a variable to change, or a value to take away, as each
// function says. `out` is a place without a value in it. Those that can fail give 0 then,
// and leave the reason in the context.
use super::*;
use crate::ir::{Op, Test};
use std::{cell::Cell, mem::offset_of, ptr};

/// What machine code and the functions here share. Its address is part of the code.
pub struct Ctx {
    pub vm: *mut Vm,
    pub error: Option<String>,
    /// The CSV files of loops, innermost last.
    pub(super) rows: Vec<data::Rows>,
}
impl Default for Ctx {
    fn default() -> Self {
        Self {
            vm: ptr::null_mut(),
            error: None,
            rows: vec![],
        }
    }
}
pub const VM: i32 = offset_of!(Ctx, vm) as i32;
pub const RNG: i32 = offset_of!(Vm, rng) as i32;
pub const ATTEMPTS: i32 = offset_of!(Vm, attempts) as i32;

/// Kinds of values, as their first byte.
pub mod tag {
    pub const INT: i64 = 0;
    pub const REAL: i64 = 1;
    pub const BOOL: i64 = 2;
    pub const UNIT: i64 = 4;
    pub const MISSING: i64 = 5;
    /// From here on a value is the address of a block with its number of owners in front.
    pub const TEXT: i64 = 6;
    pub const LIST: i64 = 7;
    pub const DICT: i64 = 8;
    pub const STRUCT: i64 = 9;
}
/// How an array stores its elements, as the first byte.
pub mod stored {
    /// Like the next kind, in which numbers may be missing.
    pub const INT: i64 = 0;
    pub const MIXED: i64 = 2;
    pub const BOOL: i64 = 5;
    /// Like the next kind, in which numbers may be missing. It is the last one.
    pub const REAL: i64 = 6;
}
/// Where the parts of values are in memory.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// In the block of an array: how it stores the elements, their address, how many there
    /// are, and for how many there is room.
    pub stored: i32,
    pub data: i32,
    pub len: i32,
    pub room: i32,
    /// In the block of a Dict: a byte that is zero when it has few names, the address of these,
    /// and how many there are.
    pub many: i32,
    pub names: i32,
    pub count: i32,
}
/// Beside each other in a Dict with few names: the address and the length of a name, and its
/// value.
pub const NAME: usize = offset_of!(Named, 0);
pub const NAMED: usize = offset_of!(Named, 1);
/// Bytes in front of what an `Rc` holds.
pub const COUNTS: usize = 16;
/// In the block of a struct: its shape, and the value of its first field.
pub const SHAPE: usize = offset_of!(StructHead, shape);
pub const FIELDS: usize = size_of::<StructHead>();
impl Layout {
    /// Looks at real values, because Rust promises little about some of it. None: something
    /// is not where machine code expects it.
    pub fn find() -> Option<Self> {
        fn words<T>(v: &Vec<T>) -> Option<[usize; 3]> {
            // SAFETY: a Vec is three words, whatever their order is.
            let all = unsafe { ptr::from_ref(v).cast::<[usize; 3]>().read() };
            let at = |x: usize| all.iter().position(|&w| w == x);
            let known = [v.as_ptr().addr(), v.len(), v.capacity()].map(at);
            let [Some(data), Some(len), Some(room)] = known else {
                return None;
            };
            (size_of::<Vec<T>>() == 24 && data + len + room == 3).then_some([data, len, room])
        }
        fn few<T>(x: T, y: T) -> Vec<T> {
            let mut v = Vec::with_capacity(5);
            v.extend([x, y]);
            v
        }
        fn block<T: ?Sized>(x: &Rc<T>) -> usize {
            // SAFETY: an Rc starts with the address of its block.
            unsafe { ptr::from_ref(x).cast::<usize>().read() }
        }
        let order = words(&few(1i64, 2))?;
        let same = words(&few(1f64, 2.))? == order
            && words(&few(Value::Unit, Value::Int(3)))? == order
            && words(&few(false, true))? == order;
        // The owners come first, and what they own after 16 bytes.
        let list = Rc::new(Buffer::Int(few(3, 4)));
        let other = list.clone();
        let start = block(&list);
        // SAFETY: the block starts with a word.
        let owners = unsafe { ptr::with_exposed_provenance::<usize>(start).read() };
        let dict = Rc::new(Fields::new());
        let counts = Rc::as_ptr(&other).expose_provenance() == start + COUNTS
            && Rc::as_ptr(&dict).addr() == block(&dict) + COUNTS;
        static SHAPE: Shape = Shape {
            name: "",
            kind: "",
            fields: &[],
        };
        fn first<T>(x: &T) -> i64 {
            // SAFETY: a value and an array start with a byte for their kind.
            unsafe { ptr::from_ref(x).cast::<u8>().read() }.into()
        }
        let kinds = [
            (Value::Int(1), tag::INT),
            (Value::F64(1.), tag::REAL),
            (Value::Bool(true), tag::BOOL),
            (Value::Unit, tag::UNIT),
            (Value::Missing, tag::MISSING),
            (Value::String("".into()), tag::TEXT),
            (Value::Array(other.clone()), tag::LIST),
            (Value::Dict(dict.clone()), tag::DICT),
            (Value::Struct(Struct::new(&SHAPE, [])), tag::STRUCT),
        ];
        let arrays = [
            (Buffer::Int(vec![]), stored::INT),
            (Buffer::MaybeInt(vec![]), stored::INT + 1),
            (Buffer::Mixed(vec![]), stored::MIXED),
            (Buffer::Bool(vec![]), stored::BOOL),
            (Buffer::Real(vec![]), stored::REAL),
            (Buffer::MaybeReal(vec![]), stored::REAL + 1),
        ];
        let kinds = kinds.iter().all(|(x, tag)| first(x) == *tag)
            && arrays.iter().all(|(x, how)| first(x) == *how);
        let sizes = size_of::<Value>() == 16 && size_of::<Buffer>() == 40;
        let after = |word: usize| (COUNTS + 8 + 8 * word) as i32;
        let [data, len, room] = order;
        // A Dict with few names has them in a Vec, after its kind and the last place.
        let names = ["a", "b", "c"].map(|s| (Rc::from(s), Value::Unit));
        let dict = Rc::new(Fields::from(names));
        let names = dict.unordered();
        let start = block(&dict);
        // SAFETY: all of these are inside of the block and have a value.
        let there = unsafe {
            let word = |at: i32| {
                let at = start + at as usize;
                ptr::with_exposed_provenance::<usize>(at).read()
            };
            let first = ptr::from_ref(names).cast::<u8>();
            let [name, count] = first.add(NAME).cast::<[usize; 2]>().read();
            word(COUNTS as i32) & 0xff == 0
                && word(after(data)) == names.as_ptr().addr()
                && word(after(len)) == names.len()
                && Rc::as_ptr(&names[0].0).addr() == name + COUNTS
                && count == 1
        };
        let many = Rc::new(Fields::from_iter(
            (0..2 * Fields::FEW).map(|i| (Rc::from(i.to_string()), Value::Unit)),
        ));
        let kinds = kinds && size_of::<Named>() == 32 && first(&*many) == 1;
        (same && owners == 2 && counts && kinds && sizes && there).then(|| Self {
            stored: COUNTS as i32,
            data: after(data),
            len: after(len),
            room: after(room),
            many: COUNTS as i32,
            names: after(data),
            count: after(len),
        })
    }
}

/// Errors that machine code finds itself.
pub mod fault {
    pub const OVERFLOW: i64 = 0;
    pub const ZERO: i64 = 1;
    pub const BOUNDS: i64 = 2;
    pub const DEEP: i64 = 3;
    pub const FINITE: i64 = 4;
    pub const PUSH: i64 = 5;
    pub const SET_AT: i64 = 6;
    pub const PUT: i64 = 7;
    pub const SHIFT: i64 = 8;
    pub const STOP: i64 = 9;
    pub const ALL: [&str; 10] = [
        "integer overflow",
        "division by zero",
        "index out of bounds",
        "call depth exceeded",
        "expected a finite number",
        "invalid arguments to push",
        "invalid arguments to set_at",
        "invalid arguments to put",
        "a shift must be 0 to 63 places",
        "stopped",
    ];
}
/// A call that the code cannot make itself. Its address is part of the code.
pub struct Outside {
    pub name: Word,
    pub(super) way: Way,
    pub line: usize,
    /// The kind of value it gives, when the code relies on it.
    pub gives: Option<i64>,
}
/// A place of the program that asks for a name, which it mostly finds where it was the last
/// time. Its address is part of the code.
#[repr(C)]
pub struct Site {
    /// The place among the names of a Dict.
    pub at: Cell<usize>,
    name: Rc<str>,
    line: usize,
    /// Whether the program wrote the name as a field.
    as_field: bool,
}
impl Site {
    pub fn new(name: &str, line: usize, as_field: bool) -> Self {
        Self {
            at: Cell::default(),
            name: name.into(),
            line,
            as_field,
        }
    }
    /// Where the name is.
    fn position(&self, d: &Fields) -> Option<usize> {
        let right = |x: &Named| short::same(x.0.as_bytes(), self.name.as_bytes());
        let last = self.at.get();
        if d.unordered().get(last).is_some_and(right) {
            return Some(last);
        }
        let at = d.position(&self.name)?;
        self.at.set(at);
        Some(at)
    }
    fn find<'d>(&self, d: &'d Fields) -> Option<&'d Value> {
        self.position(d).map(|i| &d.unordered()[i].1)
    }
    fn missing(&self) -> String {
        let what = if self.as_field { "field" } else { "key" };
        format!("missing {what} {}", self.name)
    }
}
impl Ctx {
    /// Remembers what went wrong in a line of the program, which is 0 when whoever runs the
    /// code adds the line.
    #[cold]
    fn fail(&mut self, line: usize, e: String) -> usize {
        // SAFETY: the Vm that runs the code is there until the code returns.
        let vm = unsafe { &*self.vm };
        self.error = Some(if line == 0 {
            e
        } else {
            vm.placed(e, |e| at_line(&line, e))
        });
        0
    }
    fn end<T>(&mut self, line: usize, r: R<T>, out: impl FnOnce(T)) -> usize {
        match r {
            Ok(x) => {
                out(x);
                1
            }
            Err(e) => self.fail(line, e),
        }
    }
}
type Context = *mut Ctx;
type Given = *const Value;
type Place = *mut Value;

pub unsafe extern "C" fn fault(ctx: Context, line: usize, what: usize) {
    // SAFETY: see the top.
    unsafe { (*ctx).fail(line, fault::ALL[what].into()) };
}
/// `int` or `round` of a number that has no Int.
pub unsafe extern "C" fn not_whole(ctx: Context, x: f64, line: usize) {
    let what = if x.is_finite() {
        fault::OVERFLOW
    } else {
        fault::FINITE
    };
    // SAFETY: see the top.
    unsafe { fault(ctx, line, what as usize) }
}
/// A function that was called in this line failed.
pub unsafe extern "C" fn passed(ctx: Context, line: usize, f: *const Function) {
    // SAFETY: see the top. The code keeps the function.
    unsafe {
        let e = (*ctx).error.take().unwrap_or_default();
        let e = (*(*ctx).vm).placed(e, |e| (*f).annotate(e));
        (*ctx).fail(line, e);
    }
}
/// Ends a value whose owner is the last one, or that has none.
pub unsafe extern "C" fn release(x: Place) {
    // SAFETY: see the top.
    unsafe { ptr::drop_in_place(x) }
}
/// Adds a value, which is taken away, to the end of the array in a variable.
pub unsafe extern "C" fn push(list: Place, x: Place) {
    // SAFETY: see the top.
    unsafe {
        let x = x.read();
        let Value::Array(items) = &mut *list else {
            unreachable!("not an array")
        };
        if let Buffer::Mixed(v) = items.as_ref()
            && !v.is_empty()
        {
            let Buffer::Mixed(v) = Buffer::own(items, 1) else {
                unreachable!()
            };
            v.push(x)
        } else {
            Buffer::write(items, None, &x)
        }
    }
}
/// Fails when registers do not say what is in memory: the address of the elements, and how many
/// can be read, changed and added there.
#[cfg(test)]
pub unsafe extern "C" fn agrees(list: Given, data: usize, seen: usize, mine: usize, room: usize) {
    // SAFETY: see the top.
    let Value::Array(items) = (unsafe { &*list }) else {
        unreachable!("not an array")
    };
    let (start, all, most, plain) = match items.as_ref() {
        Buffer::Int(v) => (v.as_ptr().addr(), v.len(), v.capacity(), true),
        Buffer::MaybeInt(v) => (v.as_ptr().addr(), v.len(), v.capacity(), false),
        Buffer::Mixed(v) => (v.as_ptr().addr(), v.len(), v.capacity(), true),
        Buffer::Bool(v) => (v.as_ptr().addr(), v.len(), v.capacity(), true),
        Buffer::Real(v) => (v.as_ptr().addr(), v.len(), v.capacity(), true),
        Buffer::MaybeReal(v) => (v.as_ptr().addr(), v.len(), v.capacity(), false),
        _ => (0, 0, 0, false),
    };
    let alone = Rc::strong_count(items) == 1 && plain;
    assert!(
        seen == 0 || (data, seen) == (start, all),
        "{seen} are read, {all} are there"
    );
    assert!(
        mine == 0 || alone && (data, mine) == (start, all),
        "{mine} of {all} change"
    );
    assert!(
        room == 0 || alone && (data, room, seen) == (start, most, all),
        "{room} of {most}"
    )
}
/// The same for an array inside of another value, with what was known about it and what a new
/// look at it says.
#[cfg(test)]
pub extern "C" fn row_agrees(
    data: usize,
    new_data: usize,
    seen: usize,
    new_seen: usize,
    mine: usize,
    new_mine: usize,
) {
    assert!(
        seen == 0 || (data, seen) == (new_data, new_seen),
        "{seen} are read, {new_seen} are there"
    );
    assert!(
        mine == 0 || (data, mine) == (new_data, new_mine),
        "{mine} of {new_mine} change"
    )
}
/// Fails when a number is not what the code took it for.
#[cfg(test)]
pub extern "C" fn alike(known: u64, new: u64) {
    assert_eq!(known, new, "the code knew something else")
}
/// Changes an element. Takes the value away if that works.
pub unsafe extern "C" fn set(ctx: Context, list: Place, i: usize, x: Place, line: usize) -> usize {
    // SAFETY: see the top.
    unsafe {
        let Value::Array(items) = &mut *list else {
            unreachable!("not an array")
        };
        if i >= items.len() {
            return (*ctx).fail(line, fault::ALL[fault::BOUNDS as usize].into());
        }
        Buffer::write(items, Some(i), &x.read());
        1
    }
}
/// The same for an element of the array at `i` in the array.
pub unsafe extern "C" fn set_inside(
    ctx: Context,
    list: Place,
    i: usize,
    at: usize,
    x: Place,
    line: usize,
) -> usize {
    // SAFETY: see the top.
    unsafe {
        let Value::Array(items) = &mut *list else {
            unreachable!("not an array")
        };
        if i >= items.len() {
            return (*ctx).fail(line, fault::ALL[fault::BOUNDS as usize].into());
        }
        let Buffer::Mixed(rows) = Rc::make_mut(items) else {
            unreachable!("not an array of arrays")
        };
        set(ctx, &raw mut rows[i], at, x, line)
    }
}
/// Gives a name in the Dict of a variable a value, which is taken away.
pub unsafe extern "C" fn put_known(dict: Place, site: *const Site, x: Place) {
    // SAFETY: see the top. The code keeps the site.
    unsafe {
        let Value::Dict(d) = &mut *dict else {
            unreachable!("not a Dict")
        };
        let (d, site, x) = (Rc::make_mut(d), &*site, x.read());
        match site.position(d) {
            Some(i) => d.set(i, x),
            None => _ = d.put(&site.name, x, || site.name.clone()),
        }
    }
}
/// The same for a name that is only known now.
pub unsafe extern "C" fn put(dict: Place, key: Given, x: Place) {
    // SAFETY: see the top.
    unsafe {
        let (Value::Dict(d), Value::String(key)) = (&mut *dict, &*key) else {
            unreachable!("not a Dict with text")
        };
        // The name may be a value of the Dict, whose place in memory may change.
        let key = key.as_str();
        Rc::make_mut(d).put(key, x.read(), || key.into());
    }
}
/// Adds the printed form of the pieces to the text in a variable.
pub unsafe extern "C" fn append(text: Place, pieces: Given, count: usize) {
    // SAFETY: see the top.
    unsafe {
        let pieces = std::slice::from_raw_parts(pieces, count);
        let Value::String(text) = &mut *text else {
            unreachable!("not a text")
        };
        // A piece may be the text itself, which must not grow before it was read.
        let own = |x: &Value| matches!(x, Value::String(s) if ptr::eq(s, text) || s.0 == text.0);
        if pieces.iter().any(own) {
            let more = joined(pieces);
            return text.push_str(&more);
        }
        for x in pieces {
            write_piece(text, x)
        }
    }
}
fn write_piece(text: &mut Str, x: &Value) {
    match x {
        Value::String(s) => text.push_str(s),
        Value::Int(x) => text.push_int(*x),
        x => {
            if let Value::F64(x) = x
                && let Some(x) = Decimal::new(*x, false)
            {
                return text.push_str(x.as_str());
            }
            let done = std::fmt::Write::write_fmt(text, format_args!("{x}"));
            done.expect("writing to text cannot fail")
        }
    }
}
/// About how many bytes the printed forms take.
fn room(pieces: &[Value]) -> usize {
    // Numbers take little room, and it grows for anything else.
    let one = |x: &Value| match x {
        Value::String(s) => s.len(),
        _ => 8,
    };
    pieces.iter().map(one).sum()
}
fn joined(pieces: &[Value]) -> Str {
    let mut new = Str::with_room(room(pieces));
    for x in pieces {
        write_piece(&mut new, x)
    }
    new
}
/// Makes a text longer, like `append`. One that is short, or that others have too, gets just
/// as much room as it needs.
pub unsafe extern "C" fn extend(text: Place, pieces: Given, count: usize) {
    const LONG: usize = 256;
    // SAFETY: see the top.
    unsafe {
        let Value::String(old) = &mut *text else {
            unreachable!("not a text")
        };
        if old.len() >= LONG && old.is_alone() {
            return append(text, pieces, count);
        }
        let pieces = std::slice::from_raw_parts(pieces, count);
        let mut new = Str::with_room(old.len() + room(pieces));
        new.push_str(old);
        for x in pieces {
            write_piece(&mut new, x)
        }
        *old = new
    }
}
/// Only keeps a part of the value in a variable, like `slice`.
pub unsafe extern "C" fn cut(ctx: Context, x: Place, start: i64, end: i64, line: usize) -> usize {
    // SAFETY: see the top.
    unsafe {
        let Value::Array(items) = &mut *x else {
            unreachable!("not an array")
        };
        let r = text::cut(items, start, end);
        (*ctx).end(line, r, |()| {})
    }
}
/// The printed forms of the pieces as one text.
pub unsafe extern "C" fn join(pieces: Given, count: usize, out: Place) {
    // SAFETY: see the top.
    unsafe {
        let pieces = std::slice::from_raw_parts(pieces, count);
        let text = match pieces {
            [Value::String(s)] => s.clone(),
            [x] => Str::show(x),
            // As the interpreter does it: nothing is copied for empty text.
            [Value::String(a), Value::String(b)] if b.is_empty() => a.clone(),
            [Value::String(a), Value::String(b)] if a.is_empty() => b.clone(),
            [Value::String(a), Value::String(b)] => Str::of(&[a, b]),
            _ => joined(pieces),
        };
        out.write(Value::String(text))
    }
}
/// The digits of a number.
pub unsafe extern "C" fn digits(x: i64, out: Place) {
    // SAFETY: see the top.
    unsafe { out.write(Value::String(Str::number(x))) }
}
/// Whether two texts are the same.
pub unsafe extern "C" fn same(a: Given, b: Given) -> usize {
    // SAFETY: see the top.
    match unsafe { (&*a, &*b) } {
        (Value::String(a), Value::String(b)) => usize::from(a == b),
        _ => unreachable!("not two texts"),
    }
}
pub const OPS: [Op; 5] = [Op::Add, Op::Sub, Op::Mul, Op::Div, Op::Rem];
pub const TESTS: [Test; 6] = [
    Test::Less,
    Test::LessEqual,
    Test::Greater,
    Test::GreaterEqual,
    Test::Equal,
    Test::NotEqual,
];
/// An operator for any two values, by its place in `OPS`.
pub unsafe extern "C" fn calc(
    ctx: Context,
    op: usize,
    a: Given,
    b: Given,
    out: Place,
    line: usize,
) -> usize {
    // SAFETY: see the top.
    unsafe {
        let r = OPS[op].on((*a).clone(), (*b).clone());
        (*ctx).end(line, r, |x| out.write(x))
    }
}
/// A comparison of any two values, by its place in `TESTS`. Gives 1 for false and 2 for true.
pub unsafe extern "C" fn test(ctx: Context, test: usize, a: Given, b: Given, line: usize) -> usize {
    // SAFETY: see the top.
    unsafe {
        match TESTS[test].on((*a).clone(), (*b).clone()) {
            Ok(Value::Bool(x)) => 1 + usize::from(x),
            Ok(x) => unreachable!("a comparison gave {x:?}"),
            Err(e) => (*ctx).fail(line, e),
        }
    }
}
/// Where a part of any value is. A new value goes to `out`, which holds Unit.
pub unsafe extern "C" fn index(
    ctx: Context,
    a: Given,
    key: Given,
    out: Place,
    line: usize,
) -> Given {
    // SAFETY: see the top.
    unsafe {
        let there = match (&*a, &*key) {
            (Value::Array(items), Value::Int(i)) => match items.as_ref() {
                Buffer::Mixed(v) => v.get(*i as usize),
                _ => None,
            },
            (a, Value::String(name)) => a.part(name),
            _ => None,
        };
        if let Some(x) = there {
            return x;
        }
        let r = super::index(&*a, &*key);
        match (*ctx).end(line, r, |x| out.write(x)) {
            0 => ptr::null(),
            _ => out,
        }
    }
}
/// The same for a name that is part of the program.
pub unsafe extern "C" fn field(ctx: Context, a: Given, site: *const Site, out: Place) -> Given {
    // SAFETY: see the top. The code keeps the site.
    unsafe {
        let site = &*site;
        let there = match &*a {
            Value::Dict(d) => site.find(d),
            a => a.part(&site.name),
        };
        if let Some(x) = there {
            return x;
        }
        let r = if site.as_field {
            super::field(&*a, &site.name)
        } else {
            super::index(&*a, &Value::String((&*site.name).into()))
        };
        match (*ctx).end(site.line, r, |x| out.write(x)) {
            0 => ptr::null(),
            _ => out,
        }
    }
}
/// The value of the name in a Dict, or null when it is not there.
pub unsafe extern "C" fn find(ctx: Context, dict: Given, site: *const Site) -> Given {
    // SAFETY: see the top. The code keeps the site.
    unsafe {
        let Value::Dict(d) = &*dict else {
            unreachable!("not a Dict")
        };
        let site = &*site;
        match site.find(d) {
            Some(x) => x,
            None => {
                (*ctx).fail(site.line, site.missing());
                ptr::null()
            }
        }
    }
}
/// Whether the name is in a Dict.
pub unsafe extern "C" fn known(dict: Given, site: *const Site) -> usize {
    // SAFETY: see the top. The code keeps the site.
    unsafe {
        let Value::Dict(d) = &*dict else {
            unreachable!("not a Dict")
        };
        usize::from((*site).find(d).is_some())
    }
}
/// An element of an array, however it is stored. What comes out has no owner of its own: it
/// must not be used after the array.
pub unsafe extern "C" fn element(
    ctx: Context,
    list: Given,
    i: usize,
    out: Place,
    line: usize,
) -> usize {
    // SAFETY: see the top.
    unsafe {
        let Value::Array(items) = &*list else {
            unreachable!("not an array")
        };
        let x = match items.as_ref() {
            Buffer::Mixed(v) => v.get(i).map(|x| ptr::read(x)),
            Buffer::Categories(ids, names) | Buffer::MaybeCategories(ids, names) => {
                ids.get(i).map(|&id| match id {
                    NO_TEXT => Value::Missing,
                    id => Value::String(ptr::read(&raw const names[usize::from(id)])),
                })
            }
            // These hold nothing that has owners.
            numbers => numbers.get(i),
        };
        let r = x.ok_or_else(|| fault::ALL[fault::BOUNDS as usize].into());
        (*ctx).end(line, r, |x| out.write(x))
    }
}
pub unsafe extern "C" fn letter(
    ctx: Context,
    text: Given,
    i: usize,
    out: Place,
    line: usize,
) -> usize {
    // SAFETY: see the top.
    unsafe {
        let Value::String(s) = &*text else {
            unreachable!("not a text")
        };
        let r = s.letter(i).map(Value::String);
        let r = r.ok_or_else(|| fault::ALL[fault::BOUNDS as usize].into());
        (*ctx).end(line, r, |x| out.write(x))
    }
}
/// The value of a name in a Dict, or null when it is not there. `place` is twice the line,
/// and one more when the program wrote the name as a field.
pub unsafe extern "C" fn lookup(ctx: Context, dict: Given, key: Given, place: usize) -> Given {
    // SAFETY: see the top.
    unsafe {
        let (Value::Dict(d), Value::String(key)) = (&*dict, &*key) else {
            unreachable!("not a Dict with text")
        };
        match d.get(key) {
            Some(x) => x,
            None => {
                let what = if place % 2 == 1 { "field" } else { "key" };
                (*ctx).fail(place / 2, format!("missing {what} {key}"));
                ptr::null()
            }
        }
    }
}
pub unsafe extern "C" fn has(dict: Given, key: Given) -> usize {
    // SAFETY: see the top.
    match unsafe { (&*dict, &*key) } {
        (Value::Dict(d), Value::String(key)) => usize::from(d.contains_key(key)),
        _ => unreachable!("not a Dict with text"),
    }
}
/// The same for any two values. Gives 1 for false and 2 for true.
pub unsafe extern "C" fn any_has(ctx: Context, a: Given, key: Given, line: usize) -> usize {
    // SAFETY: see the top.
    unsafe {
        match holds(&*a, &*key) {
            Ok(x) => 1 + usize::from(x),
            Err(e) => (*ctx).fail(line, e),
        }
    }
}
pub unsafe extern "C" fn length(x: Given) -> usize {
    // SAFETY: see the top.
    match unsafe { &*x } {
        Value::String(s) => s.count(),
        Value::Array(v) => v.len(),
        Value::Dict(d) => d.len(),
        _ => unreachable!("has no length"),
    }
}
/// One more than the length of any value.
pub unsafe extern "C" fn any_length(ctx: Context, x: Given, line: usize) -> usize {
    // SAFETY: see the top.
    unsafe {
        match count(&*x) {
            Ok(n) => n as usize + 1,
            Err(e) => (*ctx).fail(line, e),
        }
    }
}
/// Whether a value has the type that the program gives.
pub unsafe extern "C" fn check(ctx: Context, x: Given, ty: *const Rc<str>, line: usize) -> usize {
    // SAFETY: see the top. The code keeps the type.
    unsafe {
        let r = (*x).check(&*ty);
        (*ctx).end(line, r, |()| {})
    }
}
/// The block of a new struct, all of whose fields are Unit.
pub unsafe extern "C" fn block(shape: *const Shape) -> *mut StructHead {
    // SAFETY: shapes stay until the end of the program.
    let new = Struct::new(unsafe { &*shape }, []);
    std::mem::ManuallyDrop::new(new).0.as_ptr()
}
/// An array of values, which are taken away.
pub unsafe extern "C" fn list(items: Place, count: usize, out: Place) {
    // SAFETY: see the top.
    unsafe {
        let all: Vec<_> = (0..count).map(|i| items.add(i).read()).collect();
        out.write(Value::Array(Rc::new(all.into())))
    }
}
/// Names that are all different, in their order, and the places of their values.
pub type Names = Vec<(Rc<str>, usize)>;
/// A Dict of values, which are taken away.
pub unsafe extern "C" fn dict(names: *const Names, items: Place, out: Place) {
    // SAFETY: see the top. The code keeps the names.
    unsafe {
        let all = (*names).iter();
        let all = all.map(|(name, i)| (name.clone(), items.add(*i).read()));
        out.write(super::dict(if (*names).len() <= Fields::FEW {
            Fields::ordered(all.collect())
        } else {
            all.collect()
        }))
    }
}
/// A built-in function.
pub unsafe extern "C" fn outside(
    ctx: Context,
    call: *const Outside,
    args: Given,
    count: usize,
    out: Place,
) -> usize {
    // SAFETY: see the top. The code keeps the call.
    unsafe {
        let call = &*call;
        let args = std::slice::from_raw_parts(args, count);
        let r = (*(*ctx).vm).go(call.way, &call.name, args);
        given(ctx, call, r, out)
    }
}
/// What `attempt` gives for a value, which is taken away.
pub unsafe extern "C" fn worked(x: Place, out: Place) {
    // SAFETY: see the top.
    unsafe { out.write(data::result(Ok(x.read()))) }
}
/// What `attempt` gives after an error.
pub unsafe extern "C" fn caught(ctx: Context, out: Place) {
    // SAFETY: see the top.
    unsafe {
        let e = (*ctx).error.take().unwrap_or_default();
        out.write(data::result(Err(e)))
    }
}
/// Opens a CSV file for a loop.
pub unsafe extern "C" fn open_rows(ctx: Context, path: Given, line: usize) -> usize {
    // SAFETY: see the top.
    unsafe {
        let r = data::rows((*path).clone());
        let ctx = &mut *ctx;
        match r {
            Ok(rows) => {
                ctx.rows.push(rows);
                1
            }
            Err(e) => ctx.fail(line, e),
        }
    }
}
/// The next row of the last file, or 2 after the last one.
pub unsafe extern "C" fn next_row(ctx: Context, out: Place, line: usize) -> usize {
    // SAFETY: see the top.
    unsafe {
        let ctx = &mut *ctx;
        match ctx.rows.last_mut().and_then(Iterator::next) {
            Some(r) => ctx.end(line, r, |x| out.write(x)),
            None => 2,
        }
    }
}
pub unsafe extern "C" fn close_rows(ctx: Context) {
    // SAFETY: see the top.
    unsafe { (*ctx).rows.pop() };
}
/// `sum` or `mean` of a column, when the value is a table.
pub unsafe extern "C" fn column(
    ctx: Context,
    call: *const Outside,
    table: Given,
    key: *const Rc<str>,
    out: Place,
) -> usize {
    // SAFETY: see the top. The code keeps the call and the name.
    unsafe {
        let (call, key) = (&*call, &*key);
        let r = match &*table {
            Value::Frame(df) => column_of(&call.name, df, key),
            x => super::field(x, key).and_then(|x| (*(*ctx).vm).go(call.way, &call.name, &[x])),
        };
        given(ctx, call, r, out)
    }
}
unsafe fn given(ctx: Context, call: &Outside, r: R<Value>, out: Place) -> usize {
    // SAFETY: as for the callers.
    unsafe {
        (*ctx).end(call.line, r, |x| {
            // Code that takes a number for an address could do anything.
            if let Some(kind) = call.gives {
                let first = ptr::from_ref(&x).cast::<u8>().read();
                assert!(i64::from(first) == kind, "{} gave {x:?}", call.name);
            }
            out.write(x)
        })
    }
}
/// A function of the program that has no machine code.
pub unsafe extern "C" fn interpret(
    ctx: Context,
    call: *const Outside,
    args: Given,
    count: usize,
    out: Place,
    depth: usize,
) -> usize {
    // SAFETY: see the top. The code keeps the call.
    unsafe {
        let (vm, call) = (&mut *(*ctx).vm, &*call);
        let args = std::slice::from_raw_parts(args, count);
        let outer = std::mem::replace(&mut vm.depth, depth);
        let r = vm.call_values(&call.name, args);
        let vm = &mut *(*ctx).vm;
        vm.depth = outer;
        (*ctx).end(call.line, r, |x| out.write(x))
    }
}
/// `push`, `set_at`, `put` or `+` for the variable, whatever is in it.
pub unsafe extern "C" fn update(
    ctx: Context,
    call: *const Outside,
    var: Place,
    args: Given,
    count: usize,
) -> usize {
    // SAFETY: see the top. The code keeps the call.
    unsafe {
        let (call, var) = (&*call, &mut *var);
        let args = std::slice::from_raw_parts(args, count);
        let r = if &*call.name == "+" && !matches!(var, Value::String(_)) {
            let sum = Op::Add.on(var.clone(), args[0].clone());
            sum.and_then(|x| {
                x.check(var.ty())?;
                *var = x;
                Ok(())
            })
        } else {
            var.update(&call.name, args)
        };
        (*ctx).end(call.line, r, |()| {})
    }
}
/// Whether a variable can have a new value, which must have the type of the old one.
pub unsafe extern "C" fn must_fit(ctx: Context, var: Given, x: Given, line: usize) -> usize {
    // SAFETY: see the top.
    unsafe {
        let r = (*x).check((*var).ty());
        (*ctx).end(line, r, |()| {})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn values_are_where_machine_code_looks() {
        let at = Layout::find().expect("the layout is known");
        let words = [at.data, at.len, at.room];
        assert!(words.iter().all(|x| x % 8 == 0 && *x > 16), "{at:?}");
        assert_eq!(size_of::<Option<Value>>(), 16);
        assert_eq!((SHAPE, FIELDS), (8, 16));
    }
}
