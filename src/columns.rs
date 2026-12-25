// Whole columns at a time: choosing rows by their values and computing new columns. The rows
// are done in small pieces with the same few steps, and large tables go to several cores.
// Whatever is unusual gives nothing at all. The caller then goes through the rows one after
// the other, which finds the same values or the first error.
use super::*;
use groups::Rows;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// What a value is, if tables can work with it.
#[derive(Clone, Copy)]
pub enum Item<'a> {
    Int(i64),
    Real(f64),
    Single(f32),
    Text(&'a Str),
    Bool(bool),
    Missing,
    Other,
}
/// A value that other threads may look at.
#[repr(transparent)]
pub struct Shared(Value);
// SAFETY: `get` reads what a value is and never touches the number of owners that some have.
// Nobody changes the values while they are borrowed.
unsafe impl Sync for Shared {}
impl Shared {
    pub fn all(values: &[Value]) -> &[Self] {
        // SAFETY: both types have the same layout.
        unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), values.len()) }
    }
    #[inline(always)]
    pub fn get(&self) -> Item<'_> {
        match &self.0 {
            Value::Int(x) => Item::Int(*x),
            Value::F64(x) => Item::Real(*x),
            Value::F32(x) => Item::Single(*x),
            Value::String(x) => Item::Text(x),
            Value::Bool(x) => Item::Bool(*x),
            Value::Missing => Item::Missing,
            _ => Item::Other,
        }
    }
}

/// How the value of a row compares with another one. All are false if they are the same.
#[derive(Clone, Copy, Default)]
struct Compared {
    less: bool,
    greater: bool,
    missing: bool,
    /// They cannot be compared.
    odd: bool,
}
const MISSING: Compared = Compared {
    less: false,
    greater: false,
    missing: true,
    odd: false,
};
const ODD: Compared = Compared {
    missing: false,
    odd: true,
    ..MISSING
};
#[inline(always)]
fn order<T: PartialOrd>(a: T, b: T) -> Compared {
    Compared {
        less: a < b,
        greater: a > b,
        missing: false,
        odd: !(a <= b || a > b),
    }
}
fn texts(a: &str, b: &str) -> Compared {
    let order = a.cmp(b);
    Compared {
        less: order.is_lt(),
        greater: order.is_gt(),
        ..Compared::default()
    }
}
/// The rows that compare in one of the wanted ways: less, the same or greater.
pub fn filter(
    c: &Buffer,
    rows: &Rows,
    wanted: [bool; 3],
    than: &Value,
    workers: usize,
) -> Option<RowMap> {
    let number = than.num();
    match c {
        Buffer::Int(v) => match (than, number) {
            (Value::Int(k), _) => choose(v, rows, wanted, workers, |x| order(*x, *k)),
            (_, k) => {
                let k = k.ok()?;
                choose(v, rows, wanted, workers, |x| order(*x as f64, k))
            }
        },
        Buffer::MaybeInt(v) => match (than, number) {
            (Value::Int(k), _) => choose(v, rows, wanted, workers, |x| match *x {
                NO_INT => MISSING,
                x => order(x, *k),
            }),
            (_, k) => {
                let k = k.ok()?;
                choose(v, rows, wanted, workers, |x| match *x {
                    NO_INT => MISSING,
                    x => order(x as f64, k),
                })
            }
        },
        Buffer::Real(v) => {
            let k = number.ok()?;
            choose(v, rows, wanted, workers, |x| order(*x, k))
        }
        Buffer::MaybeReal(v) => {
            let k = number.ok()?;
            choose(v, rows, wanted, workers, |x| match no_real(*x) {
                true => MISSING,
                false => order(*x, k),
            })
        }
        Buffer::Categories(ids, dict) | Buffer::MaybeCategories(ids, dict) => {
            let Value::String(k) = than else { return None };
            // Each text is compared once.
            let known: Vec<_> = dict.iter().map(|x| texts(x, k)).collect();
            choose(ids, rows, wanted, workers, |id| {
                known.get(*id as usize).copied().unwrap_or(MISSING)
            })
        }
        Buffer::Bool(v) => {
            let Value::Bool(k) = than else { return None };
            choose(v, rows, wanted, workers, |x| order(*x, *k))
        }
        Buffer::Mixed(v) => {
            let v = Shared::all(v);
            match (than, number) {
                (Value::String(k), _) => {
                    let k = k.as_str();
                    choose(v, rows, wanted, workers, |x| match x.get() {
                        Item::Text(x) => texts(x, k),
                        Item::Missing => MISSING,
                        _ => ODD,
                    })
                }
                (Value::Bool(k), _) => choose(v, rows, wanted, workers, |x| match x.get() {
                    Item::Bool(x) => order(x, *k),
                    Item::Missing => MISSING,
                    _ => ODD,
                }),
                (_, k) => {
                    let k = k.ok()?;
                    let whole = match than {
                        Value::Int(k) => Some(*k),
                        _ => None,
                    };
                    choose(v, rows, wanted, workers, |x| match x.get() {
                        Item::Int(x) => match whole {
                            Some(k) => order(x, k),
                            None => order(x as f64, k),
                        },
                        Item::Real(x) => order(x, k),
                        Item::Single(x) => order(f64::from(x), k),
                        Item::Missing => MISSING,
                        _ => ODD,
                    })
                }
            }
        }
    }
}
/// The rows that have a value, for a column in which some may be missing.
pub fn present(c: &Buffer, rows: &Rows, workers: usize) -> Option<RowMap> {
    fn those<T: Sync>(
        v: &[T],
        rows: &Rows,
        workers: usize,
        missing: impl Fn(&T) -> bool + Sync,
    ) -> Option<RowMap> {
        choose(v, rows, [true; 3], workers, |x| Compared {
            missing: missing(x),
            ..Compared::default()
        })
    }
    match c {
        Buffer::Int(_) | Buffer::Real(_) | Buffer::Categories(..) | Buffer::Bool(_) => None,
        Buffer::Mixed(v) => those(Shared::all(v), rows, workers, |x| {
            matches!(x.get(), Item::Missing)
        }),
        Buffer::MaybeInt(v) => those(v, rows, workers, |x| *x == NO_INT),
        Buffer::MaybeReal(v) => those(v, rows, workers, |x| no_real(*x)),
        Buffer::MaybeCategories(ids, _) => those(ids, rows, workers, |id| *id == NO_TEXT),
    }
}
fn choose<T: Sync>(
    values: &[T],
    rows: &Rows,
    wanted: [bool; 3],
    workers: usize,
    compare: impl Fn(&T) -> Compared + Sync,
) -> Option<RowMap> {
    match rows {
        Rows::Span(r) => {
            let values = &values[r.clone()];
            let marks = marks(r.len(), wanted, workers, |at| {
                values[at].iter().map(&compare)
            })?;
            Some(found(&marks, workers, rows))
        }
        Rows::Ids(v) => {
            let marks = marks(v.len(), wanted, workers, |at| {
                v[at].iter().map(|i| compare(&values[*i]))
            })?;
            Some(found(&marks, workers, rows))
        }
    }
}
/// One bit for every row.
fn marks<I: Iterator<Item = Compared>>(
    len: usize,
    [less, same, greater]: [bool; 3],
    workers: usize,
    compare: impl Fn(std::ops::Range<usize>) -> I + Sync,
) -> Option<Vec<u64>> {
    let piece = parallel::piece(len, workers).div_ceil(64);
    let mut marks = vec![0u64; len.div_ceil(64)];
    let odd = AtomicBool::new(false);
    let parts = marks.chunks_mut(piece).enumerate().collect();
    parallel::jobs(parts, |(i, part): (usize, &mut [u64])| {
        let mut any = 0;
        for (mark, start) in part.iter_mut().zip((i * piece * 64..len).step_by(64)) {
            let end = (start + 64).min(len);
            let mut all = [0u64; 4];
            for (bit, x) in compare(start..end).enumerate() {
                all[0] |= u64::from(x.less) << bit;
                all[1] |= u64::from(x.greater) << bit;
                all[2] |= u64::from(x.missing) << bit;
                all[3] |= u64::from(x.odd) << bit
            }
            let equal = u64::MAX >> (64 - (end - start)) & !(all[0] | all[1] | all[2]);
            let take = |wanted: bool, bits: u64| if wanted { bits } else { 0 };
            *mark = take(less, all[0]) | take(same, equal) | take(greater, all[1]);
            any |= all[3]
        }
        if any != 0 {
            odd.store(true, Relaxed)
        }
    });
    (!odd.into_inner()).then_some(marks)
}
/// Those of the rows that have their bit.
fn found(marks: &[u64], workers: usize, rows: &Rows) -> RowMap {
    match rows {
        Rows::Span(r) => numbers(marks, workers, |i| r.start + i, true),
        Rows::Ids(v) => numbers(marks, workers, |i| v[i], false),
    }
}
/// `span` says that rows are next to each other when their bits are.
fn numbers(
    marks: &[u64],
    workers: usize,
    row: impl Fn(usize) -> usize + Sync,
    span: bool,
) -> RowMap {
    let ones = |marks: &[u64]| marks.iter().map(|m| m.count_ones() as usize).sum::<usize>();
    let count = ones(marks);
    let Some(first) = marks.iter().position(|m| *m != 0) else {
        return RowMap::Span(0..0);
    };
    let last = marks.iter().rposition(|m| *m != 0).unwrap();
    let start = 64 * first + marks[first].trailing_zeros() as usize;
    let end = 64 * (last + 1) - marks[last].leading_zeros() as usize;
    if span && end - start == count {
        return RowMap::Span(row(start)..row(end - 1) + 1);
    }
    let mut rows = vec![0; count];
    let piece = parallel::piece(64 * marks.len(), workers).div_ceil(64);
    let (mut rest, mut parts) = (&mut rows[..], vec![]);
    for (i, marks) in marks.chunks(piece).enumerate() {
        let part;
        (part, rest) = rest.split_at_mut(ones(marks));
        parts.push((64 * i * piece, marks, part))
    }
    parallel::jobs(parts, |(start, marks, part)| {
        let mut part = part.iter_mut();
        for (i, mark) in marks.iter().enumerate() {
            let mut left = *mark;
            while left != 0 {
                let at = start + 64 * i + left.trailing_zeros() as usize;
                *part.next().unwrap() = row(at);
                left &= left - 1
            }
        }
    });
    RowMap::Ids(rows)
}

/// So many values are computed at a time.
const LANE: usize = 512;
/// The numbers of a column.
#[derive(Clone, Copy)]
enum Numbers<'a> {
    Ints(&'a [i64]),
    Reals(&'a [f64]),
    MaybeInts(&'a [i64]),
    MaybeReals(&'a [f64]),
    Mixed(&'a [Shared]),
    Int(i64),
    Real(f64),
}
/// What a column holds in some rows.
#[derive(Default)]
struct Kinds {
    reals: bool,
    missing: bool,
}
impl<'a> Numbers<'a> {
    fn new(c: &'a Buffer) -> Option<Self> {
        Some(match c {
            Buffer::Int(v) => Self::Ints(v),
            Buffer::Real(v) => Self::Reals(v),
            Buffer::MaybeInt(v) => Self::MaybeInts(v),
            Buffer::MaybeReal(v) => Self::MaybeReals(v),
            Buffer::Mixed(v) => Self::Mixed(Shared::all(v)),
            Buffer::Categories(..) | Buffer::MaybeCategories(..) | Buffer::Bool(_) => return None,
        })
    }
    /// Gives nothing if there is something else than Int, Float64 and missing values.
    fn kinds(&self, rows: &Rows) -> Option<Kinds> {
        fn see<T>(v: &[T], rows: &Rows, f: impl FnMut(&T)) {
            let mut f = f;
            match rows {
                Rows::Span(r) => v[r.clone()].iter().for_each(f),
                Rows::Ids(ids) => ids.iter().for_each(|i| f(&v[*i])),
            }
        }
        let [mut reals, mut missing, mut others] = [false; 3];
        match self {
            Self::Ints(_) | Self::Int(_) => (),
            Self::Reals(_) | Self::Real(_) => reals = true,
            Self::MaybeInts(v) => see(v, rows, |x| missing |= *x == NO_INT),
            // Without a single one it may as well hold whole numbers.
            Self::MaybeReals(v) => see(v, rows, |x| {
                missing |= no_real(*x);
                reals |= !no_real(*x)
            }),
            Self::Mixed(v) => see(v, rows, |x| {
                reals |= matches!(x.0, Value::F64(_));
                missing |= matches!(x.0, Value::Missing);
                others |= !matches!(x.0, Value::Int(_) | Value::F64(_) | Value::Missing)
            }),
        }
        (!others).then_some(Kinds { reals, missing })
    }
    /// Copies the numbers of some rows. Instead of a missing one there is a 1, with a mark.
    #[inline(always)]
    fn read<T: Number>(&self, rows: &Rows, to: &mut [T; LANE], missing: &mut [bool; LANE]) {
        #[inline(always)]
        fn copy<X, T>(rows: &Rows, v: &[X], to: &mut [T; LANE], f: impl Fn(&X) -> T) {
            match rows {
                Rows::Span(r) => {
                    for (to, x) in to.iter_mut().zip(&v[r.clone()]) {
                        *to = f(x)
                    }
                }
                Rows::Ids(ids) => {
                    for (to, i) in to.iter_mut().zip(*ids) {
                        *to = f(&v[*i])
                    }
                }
            }
        }
        let mut own = [false; LANE];
        match self {
            Self::Ints(v) => return copy(rows, v, to, |x| T::int(*x)),
            Self::Reals(v) => return copy(rows, v, to, |x| T::real(*x)),
            Self::Int(x) => return *to = [T::int(*x); LANE],
            Self::Real(x) => return *to = [T::real(*x); LANE],
            Self::MaybeInts(v) => {
                copy(rows, v, to, |x| T::int(if *x == NO_INT { 1 } else { *x }));
                copy(rows, v, &mut own, |x| *x == NO_INT)
            }
            Self::MaybeReals(v) => {
                copy(rows, v, to, |x| match no_real(*x) {
                    true => T::int(1),
                    false => T::real(*x),
                });
                copy(rows, v, &mut own, |x| no_real(*x))
            }
            Self::Mixed(v) => {
                copy(rows, v, to, |x| match x.get() {
                    Item::Int(x) => T::int(x),
                    Item::Real(x) => T::real(x),
                    _ => T::int(1),
                });
                copy(rows, v, &mut own, |x| matches!(x.0, Value::Missing))
            }
        }
        for (all, own) in missing.iter_mut().zip(own) {
            *all |= own
        }
    }
}
trait Number: Copy + Default + Send + Sync + 'static {
    /// What stands for a missing one.
    const GAP: Self;
    fn int(x: i64) -> Self;
    fn real(x: f64) -> Self;
    /// Whether no number is the one that stands for a missing one.
    fn clear(all: &[Self; LANE], skip: &[bool; LANE]) -> bool;
    /// Gives false for a row that needs a closer look.
    fn compute(op: u8, a: &mut [Self; LANE], b: &[Self; LANE], skip: &[bool; LANE]) -> bool;
}
impl Number for i64 {
    const GAP: Self = NO_INT;
    fn int(x: i64) -> Self {
        x
    }
    fn real(_: f64) -> Self {
        unreachable!()
    }
    #[inline(always)]
    fn clear(all: &[Self; LANE], skip: &[bool; LANE]) -> bool {
        let mut fine = true;
        for (x, skip) in all.iter().zip(skip) {
            fine &= (*x != NO_INT) | skip
        }
        fine
    }
    #[inline(always)]
    fn compute(op: u8, a: &mut [Self; LANE], b: &[Self; LANE], skip: &[bool; LANE]) -> bool {
        #[inline(always)]
        fn each(
            a: &mut [i64; LANE],
            b: &[i64; LANE],
            skip: &[bool; LANE],
            f: impl Fn(i64, i64) -> (i64, bool),
        ) -> bool {
            let mut fine = true;
            for i in 0..LANE {
                let (x, over) = f(a[i], b[i]);
                a[i] = x;
                fine &= !over | skip[i]
            }
            fine
        }
        match op {
            b'+' => each(a, b, skip, i64::overflowing_add),
            b'-' => each(a, b, skip, i64::overflowing_sub),
            b'*' => each(a, b, skip, i64::overflowing_mul),
            b'/' => each(a, b, skip, |x, y| {
                x.checked_div(y).map_or((0, true), |x| (x, false))
            }),
            _ => each(a, b, skip, |x, y| {
                x.checked_rem(y).map_or((0, true), |x| (x, false))
            }),
        }
    }
}
impl Number for f64 {
    const GAP: Self = NO_REAL;
    fn int(x: i64) -> Self {
        x as f64
    }
    fn real(x: f64) -> Self {
        x
    }
    fn clear(_: &[Self; LANE], _: &[bool; LANE]) -> bool {
        // No calculation gives this one.
        true
    }
    #[inline(always)]
    fn compute(op: u8, a: &mut [Self; LANE], b: &[Self; LANE], skip: &[bool; LANE]) -> bool {
        #[inline(always)]
        fn each(a: &mut [f64; LANE], b: &[f64; LANE], f: impl Fn(f64, f64) -> f64) {
            for (a, b) in a.iter_mut().zip(b) {
                *a = f(*a, *b)
            }
        }
        match op {
            b'+' => each(a, b, |x, y| x + y),
            b'-' => each(a, b, |x, y| x - y),
            b'*' => each(a, b, |x, y| x * y),
            b'/' => each(a, b, |x, y| x / y),
            _ => each(a, b, |x, y| x % y),
        }
        let divides = matches!(op, b'/' | b'%');
        !divides
            || b.iter()
                .zip(skip)
                .fold(true, |all, (y, s)| all & ((*y != 0.) | s))
    }
}
/// A new column from one column and another one or a number. Rows that are not chosen get a
/// zero. Gives nothing for other values than Int, Float64 and missing ones, and if there
/// is an error.
pub fn compute(
    left: &Buffer,
    right: Result<&Buffer, &Value>,
    op: u8,
    rows: &Rows,
    workers: usize,
) -> Option<Buffer> {
    let a = Numbers::new(left)?;
    let b = match right {
        Ok(c) => Numbers::new(c)?,
        Err(Value::Int(x)) => Numbers::Int(*x),
        Err(Value::F64(x)) => Numbers::Real(*x),
        Err(_) => return None,
    };
    let (x, y) = (a.kinds(rows)?, b.kinds(rows)?);
    let job = Job {
        a,
        b,
        op,
        rows,
        len: left.len(),
        workers,
    };
    let gaps = x.missing || y.missing;
    Some(match (x.reals || y.reals, gaps) {
        (false, false) => Buffer::Int(job.run(gaps)?),
        (true, false) => Buffer::Real(job.run(gaps)?),
        (false, true) => Buffer::MaybeInt(job.run(gaps)?),
        (true, true) => Buffer::MaybeReal(job.run(gaps)?),
    })
}
struct Job<'a> {
    a: Numbers<'a>,
    b: Numbers<'a>,
    op: u8,
    rows: &'a Rows<'a>,
    /// Of the new column.
    len: usize,
    workers: usize,
}
impl Job<'_> {
    /// `gaps` says whether some results are missing.
    fn run<T: Number>(&self, gaps: bool) -> Option<Vec<T>> {
        let mut out = Box::new_uninit_slice(self.len);
        let odd = AtomicBool::new(false);
        let zero = T::default();
        match self.rows {
            Rows::Span(r) => {
                out[..r.start].iter_mut().for_each(|x| _ = x.write(zero));
                out[r.end..].iter_mut().for_each(|x| _ = x.write(zero));
                let piece = parallel::piece(r.len(), self.workers).next_multiple_of(LANE);
                let parts = out[r.clone()].chunks_mut(piece).enumerate().collect();
                parallel::jobs(parts, |(i, part)| {
                    let start = r.start + i * piece;
                    for (i, part) in part.chunks_mut(LANE).enumerate() {
                        let start = start + i * LANE;
                        let rows = Rows::Span(start..start + part.len());
                        let (x, fine) = self.lane::<T>(&rows, gaps);
                        for (to, x) in part.iter_mut().zip(x) {
                            to.write(x);
                        }
                        if !fine {
                            return odd.store(true, Relaxed);
                        }
                    }
                })
            }
            Rows::Ids(ids) => {
                out.iter_mut().for_each(|x| _ = x.write(zero));
                for ids in ids.chunks(LANE) {
                    let (x, fine) = self.lane(&Rows::Ids(ids), gaps);
                    for (i, x) in ids.iter().zip(x) {
                        out[*i].write(x);
                    }
                    if !fine {
                        return None;
                    }
                }
            }
        }
        if odd.into_inner() {
            return None;
        }
        // SAFETY: the parts are the whole span, all their values were written, and so were
        // those before and after it.
        Some(unsafe { out.assume_init() }.into_vec())
    }
    /// The results for some rows, and whether all are fine.
    #[inline(always)]
    fn lane<T: Number>(&self, rows: &Rows, gaps: bool) -> ([T; LANE], bool) {
        let (mut x, mut y, mut none) = ([T::int(1); LANE], [T::int(1); LANE], [false; LANE]);
        self.a.read(rows, &mut x, &mut none);
        self.b.read(rows, &mut y, &mut none);
        let mut fine = T::compute(self.op, &mut x, &y, &none);
        if gaps {
            fine &= T::clear(&x, &none);
            for (x, none) in x.iter_mut().zip(none) {
                *x = if none { T::GAP } else { *x }
            }
        }
        (x, fine)
    }
}
