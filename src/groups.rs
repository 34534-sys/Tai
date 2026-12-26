// Tables by keys: grouping and joining. Every different key gets a number, in the order in
// which they come, and the work is then done with these numbers, column by column. Each total
// goes through the rows by itself and in their order, so several cores can work on different
// totals and every sum is still the one that a single core gets.
use super::*;
use Value::{F64, Int, String as Text};
use std::borrow::Cow;

/// Rows of a table, by their places in its columns.
#[derive(Clone)]
pub enum Rows<'a> {
    Span(std::ops::Range<usize>),
    Ids(&'a [usize]),
}
impl<'a> Rows<'a> {
    pub fn of(df: &'a Frame) -> Self {
        match df.rows.as_deref() {
            None => Self::Span(0..df.len()),
            Some(RowMap::Span(r)) => Self::Span(r.clone()),
            Some(RowMap::Ids(v)) => Self::Ids(v),
        }
    }
    pub fn len(&self) -> usize {
        match self {
            Self::Span(r) => r.len(),
            Self::Ids(v) => v.len(),
        }
    }
    pub fn at(&self, i: usize) -> usize {
        match self {
            Self::Span(r) => r.start + i,
            Self::Ids(v) => v[i],
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.len()).map(|i| self.at(i))
    }
    /// The rows in parts of this many.
    pub fn parts(&self, size: usize) -> impl Iterator<Item = Self> + '_ {
        (0..self.len()).step_by(size).map(move |at| {
            let end = (at + size).min(self.len());
            match self {
                Self::Span(r) => Self::Span(r.start + at..r.start + end),
                Self::Ids(v) => Self::Ids(&v[at..end]),
            }
        })
    }
    /// Replaces a list by something for every row.
    #[inline(always)]
    pub fn fill<T>(&self, out: &mut Vec<T>, mut f: impl FnMut(usize) -> T) {
        out.clear();
        match self {
            Self::Span(r) => out.extend(r.clone().map(f)),
            Self::Ids(v) => out.extend(v.iter().map(|&i| f(i))),
        }
    }
    fn map<T>(&self, f: impl FnMut(usize) -> T) -> Vec<T> {
        let mut out = vec![];
        self.fill(&mut out, f);
        out
    }
}

/// The value of a row in a column that has keys.
#[derive(Clone, Copy)]
enum Key<'a> {
    Int(i64),
    Real(f64),
    Text(&'a Str),
    Bool(bool),
}
fn key(c: &Buffer, i: usize) -> R<Key<'_>> {
    if c.lacks(i) {
        return Err("missing group key, use fill_na or drop_na".into());
    }
    match c {
        Buffer::Int(v) | Buffer::MaybeInt(v) => Ok(Key::Int(v[i])),
        Buffer::Categories(ids, dict) | Buffer::MaybeCategories(ids, dict) => {
            Ok(Key::Text(&dict[ids[i] as usize]))
        }
        Buffer::Real(v) | Buffer::MaybeReal(v) if v[i].is_finite() => Ok(Key::Real(v[i])),
        Buffer::Real(_) | Buffer::MaybeReal(_) => Err("non-finite group key".into()),
        Buffer::Bool(v) => Ok(Key::Bool(v[i])),
        Buffer::Mixed(v) => match &v[i] {
            Text(s) => Ok(Key::Text(s)),
            Int(x) => Ok(Key::Int(*x)),
            F64(x) if x.is_finite() => Ok(Key::Real(*x)),
            Value::Bool(x) => Ok(Key::Bool(*x)),
            _ => Err("expected a homogeneous grouping column".into()),
        },
    }
}
/// The number of no key.
pub const NONE: u32 = u32::MAX;

/// Keys in some order, in the smallest form that can hold them.
enum List {
    Ints(Vec<i64>),
    All(Vec<Value>),
}
impl Default for List {
    fn default() -> Self {
        Self::Ints(vec![])
    }
}
impl List {
    fn len(&self) -> usize {
        match self {
            Self::Ints(v) => v.len(),
            Self::All(v) => v.len(),
        }
    }
    #[inline(always)]
    fn push(&mut self, key: Key) {
        match (self, key) {
            (Self::Ints(v), Key::Int(x)) => v.push(x),
            (list, key) => list.push_other(key),
        }
    }
    fn push_other(&mut self, key: Key) {
        if let Self::Ints(v) = self {
            *self = Self::All(v.iter().map(|x| Int(*x)).collect())
        }
        if let Self::All(v) = self {
            v.push(match key {
                Key::Int(x) => Int(x),
                Key::Real(x) => F64(x),
                Key::Text(s) => Text(s.clone()),
                Key::Bool(x) => Value::Bool(x),
            })
        }
    }
    fn int(&self, n: usize) -> Option<i64> {
        match self {
            Self::Ints(v) => Some(v[n]),
            Self::All(v) => match v[n] {
                Int(x) => Some(x),
                _ => None,
            },
        }
    }
    fn is(&self, n: usize, key: Key) -> bool {
        let value = match self {
            Self::Ints(v) => return matches!(key, Key::Int(x) if x == v[n]),
            Self::All(v) => &v[n],
        };
        match (value, key) {
            (Int(a), Key::Int(b)) => *a == b,
            (F64(a), Key::Real(b)) => *a == b,
            (Text(a), Key::Text(b)) => short::same(a.as_bytes(), b.as_bytes()),
            (Value::Bool(a), Key::Bool(b)) => *a == b,
            _ => false,
        }
    }
}
impl From<List> for Buffer {
    fn from(list: List) -> Self {
        match list {
            // An empty column has no type yet.
            List::Ints(v) if v.is_empty() => Self::Mixed(vec![]),
            List::Ints(v) => Self::Int(v),
            List::All(v) => v.into(),
        }
    }
}

/// Different keys. Their numbers are their places in the list.
#[derive(Default)]
struct Keys {
    all: List,
    places: Places,
    seed: u64,
    /// The numbers of the whole numbers from `base` on, which `places` need not know.
    table: Vec<u32>,
    base: i64,
}
impl Keys {
    fn new() -> Self {
        Self {
            seed: seed(),
            ..Self::default()
        }
    }
    fn hash(&self, key: Key) -> u64 {
        let number = |x: u64| short::mix(x ^ self.seed, 0xa076_1d64_78bd_642f) >> 32;
        match key {
            Key::Text(s) => short::hash(s, self.seed),
            Key::Int(x) => number(x as u64),
            // There is one zero.
            Key::Real(x) => number((x + 0.).to_bits()),
            Key::Bool(x) => number(u64::from(x)),
        }
    }
    #[inline(always)]
    fn place(&self, x: i64) -> Option<usize> {
        let at = x.wrapping_sub(self.base) as u64;
        (at < self.table.len() as u64).then_some(at as usize)
    }
    /// The number of a key, or `NONE` if it is new.
    #[inline(always)]
    fn find(&self, key: Key) -> u32 {
        if let Key::Int(x) = key
            && let Some(at) = self.place(x)
        {
            return self.table[at];
        }
        self.places
            .find(self.hash(key), |n| self.all.is(n, key))
            .map_or(NONE, |n| n as u32)
    }
    /// The number of a key, which is the next one if it is new.
    #[inline(always)]
    fn add(&mut self, key: Key) -> u32 {
        if let Key::Int(x) = key
            && let Some(at) = self.place(x)
        {
            if self.table[at] == NONE {
                self.table[at] = self.all.len() as u32;
                self.all.push(key)
            }
            return self.table[at];
        }
        self.add_other(key)
    }
    fn add_other(&mut self, key: Key) -> u32 {
        let new = self.all.len();
        let hash = self.hash(key);
        match self.places.find(hash, |n| self.all.is(n, key)) {
            Ok(n) => n as u32,
            Err(at) => {
                self.all.push(key);
                if let Key::Int(x) = key
                    && self.widen(x)
                {
                    return new as u32;
                }
                self.places.put(at, hash, new);
                new as u32
            }
        }
    }
    /// Lets the table reach the last key, a whole number, if a good part of it is used then.
    fn widen(&mut self, x: i64) -> bool {
        let x = i128::from(x);
        let (mut low, mut high) = (x, x + 1);
        if !self.table.is_empty() {
            low = low.min(i128::from(self.base));
            high = high.max(i128::from(self.base) + self.table.len() as i128)
        }
        let used = (high - low) as u128;
        if used > (2 * self.all.len() as u128).max(4096) {
            return false;
        }
        // Twice as long, so that this happens a few times only.
        let len = (2 * used as usize).max(256);
        if !self.table.is_empty() && x < i128::from(self.base) {
            low = (high - len as i128).max(i128::from(i64::MIN))
        }
        self.base = low as i64;
        self.table.clear();
        self.table.resize(len, NONE);
        for n in 0..self.all.len() {
            if let Some(x) = self.all.int(n)
                && let Some(at) = self.place(x)
            {
                self.table[at] = n as u32
            }
        }
        true
    }
}

/// What was found for the texts of one column, which are often the same ones.
#[derive(Default)]
struct Seen {
    dictionary: Vec<u32>,
    /// By where the text is in memory.
    recent: Vec<(usize, u32)>,
}
/// Not looked up yet.
const LATER: u32 = NONE - 1;
/// Finds the number of every key. Gives false if there are rows without a proper one, and
/// their number is `NONE`.
#[inline(always)]
fn number(
    c: &Buffer,
    rows: &Rows,
    seen: &mut Seen,
    out: &mut Vec<u32>,
    mut find: impl FnMut(Key) -> u32,
) -> bool {
    const RECENT: u32 = 10;
    let mut proper = true;
    match c {
        Buffer::Int(v) => rows.fill(out, |i| find(Key::Int(v[i]))),
        Buffer::MaybeInt(v) => rows.fill(out, |i| {
            if v[i] != NO_INT {
                return find(Key::Int(v[i]));
            }
            proper = false;
            NONE
        }),
        Buffer::Bool(v) => rows.fill(out, |i| find(Key::Bool(v[i]))),
        // What stands for a missing one is not finite.
        Buffer::Real(v) | Buffer::MaybeReal(v) => rows.fill(out, |i| {
            if v[i].is_finite() {
                return find(Key::Real(v[i]));
            }
            proper = false;
            NONE
        }),
        Buffer::Categories(ids, dict) | Buffer::MaybeCategories(ids, dict) => {
            seen.dictionary.resize(dict.len(), LATER);
            rows.fill(out, |i| {
                let id = ids[i] as usize;
                if id >= seen.dictionary.len() {
                    proper = false;
                    return NONE;
                }
                if seen.dictionary[id] == LATER {
                    seen.dictionary[id] = find(Key::Text(&dict[id]))
                }
                seen.dictionary[id]
            })
        }
        Buffer::Mixed(v) => {
            seen.recent.resize(1 << RECENT, (0, NONE));
            rows.fill(out, |i| match &v[i] {
                Int(x) => find(Key::Int(*x)),
                F64(x) if x.is_finite() => find(Key::Real(*x)),
                Value::Bool(x) => find(Key::Bool(*x)),
                Text(s) => {
                    let place = s.0.as_ptr() as usize;
                    let mixed = (place as u64 >> 4).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                    let last = &mut seen.recent[(mixed >> (64 - RECENT)) as usize];
                    if last.0 != place {
                        *last = (place, find(Key::Text(s)))
                    }
                    last.1
                }
                _ => {
                    proper = false;
                    NONE
                }
            })
        }
    }
    proper
}

/// Different keys of one column, or of several together.
#[derive(Default)]
struct Index {
    columns: Vec<Keys>,
    /// The number of the columns up to one of them, times `width`, plus its own number.
    pairs: Vec<(u64, Keys)>,
    spare: Vec<u32>,
}
impl Index {
    fn new(columns: usize) -> Self {
        Self {
            columns: (0..columns).map(|_| Keys::new()).collect(),
            pairs: (1..columns).map(|_| (1, Keys::new())).collect(),
            spare: vec![],
        }
    }
    /// How many different keys there are.
    fn len(&self) -> usize {
        self.pairs
            .last()
            .map_or(&self.columns[0], |x| &x.1)
            .all
            .len()
    }
    fn pair(width: u64, a: u32, b: u32) -> Key<'static> {
        Key::Int((u64::from(a) * width + u64::from(b)) as i64)
    }
    /// Finds the number of every row and adds new keys. Gives false if there are rows
    /// without a proper key.
    fn add(
        &mut self,
        cols: &[&Buffer],
        rows: &Rows,
        seen: &mut [Seen],
        out: &mut Vec<u32>,
    ) -> bool {
        let mut proper = true;
        for (i, (c, seen)) in cols.iter().zip(seen).enumerate() {
            let keys = &mut self.columns[i];
            if i == 0 {
                proper &= number(c, rows, seen, out, |key| keys.add(key));
                continue;
            }
            proper &= number(c, rows, seen, &mut self.spare, |key| keys.add(key));
            let (width, pairs) = &mut self.pairs[i - 1];
            if keys.all.len() as u64 > *width {
                let old = std::mem::replace(width, (keys.all.len() as u64).next_power_of_two());
                let known = std::mem::replace(pairs, Keys::new()).all;
                for x in (0..known.len()).filter_map(|n| known.int(n)) {
                    let (a, b) = (x as u64 / old, x as u64 % old);
                    pairs.add(Self::pair(*width, a as u32, b as u32));
                }
            }
            for (a, b) in out.iter_mut().zip(&self.spare) {
                *a = match (*a, *b) {
                    (NONE, _) | (_, NONE) => NONE,
                    (a, b) => pairs.add(Self::pair(*width, a, b)),
                }
            }
        }
        let few = |keys: &Keys| keys.all.len() < LATER as usize;
        let fine = self.columns.iter().all(few) && self.pairs.iter().all(|x| few(&x.1));
        assert!(fine, "too many different keys");
        proper
    }
    /// Finds the number of every row, or `NONE` if it has another key than those here. Gives
    /// false if there are rows without a proper key.
    fn find(&self, cols: &[&Buffer], rows: &Rows, out: &mut Vec<u32>) -> bool {
        let mut proper = true;
        let mut spare = vec![];
        for (i, (c, keys)) in cols.iter().zip(&self.columns).enumerate() {
            let mut seen = Seen::default();
            if i == 0 {
                proper &= number(c, rows, &mut seen, out, |key| keys.find(key));
                continue;
            }
            proper &= number(c, rows, &mut seen, &mut spare, |key| keys.find(key));
            let (width, pairs) = &self.pairs[i - 1];
            for (a, b) in out.iter_mut().zip(&spare) {
                *a = match (*a, *b) {
                    (NONE, _) | (_, NONE) => NONE,
                    (a, b) => pairs.find(Self::pair(*width, a, b)),
                }
            }
        }
        proper
    }
}

/// The rows of a table by their keys, for joins.
pub struct Matches {
    index: Index,
    /// Where the rows of each key start, and where the last ones end. Not needed if every key
    /// has one row.
    starts: Option<Vec<usize>>,
    rows: Vec<usize>,
}
// A row with a missing value in one of its keys never matches, even if the other table has
// such a row too.
fn check(cols: &[&Buffer], rows: &Rows) -> R<()> {
    for i in rows.iter() {
        for c in cols {
            if c.lacks(i) {
                break;
            }
            key(c, i)?;
        }
    }
    Ok(())
}
impl Matches {
    pub fn new(cols: &[&Buffer], rows: &Rows) -> R<Self> {
        let mut index = Index::new(cols.len());
        let mut seen: Vec<_> = cols.iter().map(|_| Seen::default()).collect();
        let mut ids = vec![];
        if !index.add(cols, rows, &mut seen, &mut ids) {
            check(cols, rows)?
        }
        if ids.len() == index.len() {
            return Ok(Self {
                index,
                starts: None,
                rows: rows.map(|i| i),
            });
        }
        // Counts the rows of each key, and then puts them next to each other in their order.
        let mut starts = vec![0; index.len() + 1];
        for id in ids.iter().filter(|id| **id != NONE) {
            starts[*id as usize + 1] += 1
        }
        for i in 1..starts.len() {
            starts[i] += starts[i - 1]
        }
        let mut sorted = vec![0; starts[index.len()]];
        let mut next = starts.clone();
        for (i, id) in rows.iter().zip(ids).filter(|(_, id)| *id != NONE) {
            let at = &mut next[id as usize];
            sorted[*at] = i;
            *at += 1
        }
        Ok(Self {
            index,
            starts: Some(starts),
            rows: sorted,
        })
    }
    /// The number of the key of every row, for `rows`.
    pub fn find(&self, cols: &[&Buffer], rows: &Rows) -> R<Vec<u32>> {
        let mut ids = vec![];
        if !self.index.find(cols, rows, &mut ids) {
            check(cols, rows)?
        }
        Ok(ids)
    }
    #[inline(always)]
    pub fn rows(&self, id: u32) -> &[usize] {
        if id == NONE {
            return &[];
        }
        let id = id as usize;
        match &self.starts {
            Some(starts) => &self.rows[starts[id]..starts[id + 1]],
            None => &self.rows[id..=id],
        }
    }
    /// The row of every key, if each of them has one.
    pub fn single(&self) -> Option<&[usize]> {
        self.starts.is_none().then_some(&self.rows)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Count,
    Sum,
    Mean,
    Min,
    Max,
}
#[derive(Clone, Copy)]
enum Number {
    Int(i64),
    Real(f64),
}
/// The value of a row that goes into a total.
fn input(c: &Buffer, i: usize) -> R<Number> {
    if c.lacks(i) {
        return Err("a value is missing, use fill_na or drop_na first".into());
    }
    let x = match c {
        Buffer::Int(v) | Buffer::MaybeInt(v) => return Ok(Number::Int(v[i])),
        Buffer::Real(v) | Buffer::MaybeReal(v) => v[i],
        Buffer::Mixed(v) => match &v[i] {
            Int(x) => return Ok(Number::Int(*x)),
            x => x.num()?,
        },
        _ => c.get(i).unwrap().num()?,
    };
    if !x.is_finite() {
        return Err("non-finite aggregate input".into());
    }
    Ok(Number::Real(x))
}
/// The values of some rows that go into totals.
enum Numbers<'a> {
    Ints(Cow<'a, [i64]>),
    Reals(Cow<'a, [f64]>),
    Both(Vec<Number>),
}
impl<'a> Numbers<'a> {
    /// Gives nothing if one of the values is no proper number.
    fn new(c: &'a Buffer, rows: &Rows) -> Option<Self> {
        fn some<'a, T: Copy>(v: &'a [T], rows: &Rows) -> Cow<'a, [T]> {
            match rows {
                Rows::Span(r) => v[r.clone()].into(),
                Rows::Ids(_) => rows.map(|i| v[i]).into(),
            }
        }
        let finite = |v: &[f64]| v.iter().fold(true, |all, x| all & x.is_finite());
        match c {
            Buffer::Int(v) => Some(Self::Ints(some(v, rows))),
            Buffer::MaybeInt(v) => {
                let v = some(v, rows);
                (!v.contains(&NO_INT)).then_some(Self::Ints(v))
            }
            Buffer::Real(v) | Buffer::MaybeReal(v) => {
                let v = some(v, rows);
                finite(&v).then_some(Self::Reals(v))
            }
            Buffer::Mixed(v) => {
                let mut fine = true;
                if matches!(v[rows.at(0)], Int(_)) {
                    let ints = rows.map(|i| match v[i] {
                        Int(x) => x,
                        _ => {
                            fine = false;
                            0
                        }
                    });
                    if fine {
                        return Some(Self::Ints(ints.into()));
                    }
                } else {
                    // Others become a number that is not finite.
                    let reals = rows.map(|i| match v[i] {
                        F64(x) => x,
                        Value::F32(x) => f64::from(x),
                        _ => f64::NAN,
                    });
                    if finite(&reals) {
                        return Some(Self::Reals(reals.into()));
                    }
                }
                let all = rows.iter().map(|i| input(c, i).ok());
                Some(Self::Both(all.collect::<Option<_>>()?))
            }
            Buffer::Categories(..) | Buffer::MaybeCategories(..) | Buffer::Bool(_) => None,
        }
    }
}
/// A total of whole numbers until the first decimal comes.
#[derive(Clone, Copy, Default)]
struct Total {
    any: bool,
    floating: bool,
    int: i128,
    real: f64,
    correction: f64,
}
/// One step of a sum that keeps what rounding loses.
#[inline(always)]
fn add(total: &mut [f64; 2], x: f64) {
    let [sum, lost] = total;
    let next = *sum + x;
    *lost += if sum.abs() >= x.abs() {
        (*sum - next) + x
    } else {
        (x - next) + *sum
    };
    *sum = next
}
impl Total {
    fn add(&mut self, op: Op, x: Number) {
        let first = !std::mem::replace(&mut self.any, true);
        let x = match x {
            Number::Int(x) if !self.floating => {
                let x = i128::from(x);
                self.int = match op {
                    Op::Min | Op::Max if first => x,
                    Op::Min => self.int.min(x),
                    Op::Max => self.int.max(x),
                    _ => self.int + x,
                };
                return;
            }
            Number::Int(x) => x as f64,
            Number::Real(x) => x,
        };
        if !self.floating {
            self.floating = true;
            self.real = self.int as f64
        }
        match op {
            Op::Min | Op::Max if first => self.real = x,
            Op::Min => self.real = self.real.min(x),
            Op::Max => self.real = self.real.max(x),
            _ => {
                let mut sum = [self.real, self.correction];
                add(&mut sum, x);
                [self.real, self.correction] = sum
            }
        }
    }
    /// `integer` says what an empty sum is.
    fn finish(self, op: Op, count: i64, integer: bool) -> R<Value> {
        if count == 0 && op != Op::Sum {
            return Err("empty aggregation".into());
        }
        let integer = if count == 0 { integer } else { !self.floating };
        if integer && op != Op::Mean {
            return Ok(Int(self.int.try_into().map_err(|_| "integer overflow")?));
        }
        let mut result = if integer {
            self.int as f64
        } else {
            self.real + self.correction
        };
        if op == Op::Mean {
            result /= count as f64
        }
        if !result.is_finite() {
            return Err("non-finite aggregate".into());
        }
        Ok(F64(result))
    }
}
/// The totals of all groups, in the smallest form that can hold them.
enum Totals {
    Ints(Vec<i128>),
    Reals(Vec<[f64; 2]>),
    Both(Vec<Total>),
}
impl Totals {
    fn get(&self, group: usize) -> Total {
        let some = Total {
            any: true,
            ..Total::default()
        };
        match self {
            Self::Ints(v) => v.get(group).map(|&int| Total { int, ..some }),
            Self::Reals(v) => v.get(group).map(|&[real, correction]| Total {
                floating: true,
                real,
                correction,
                ..some
            }),
            Self::Both(v) => v.get(group).copied(),
        }
        .unwrap_or_default()
    }
    fn len(&self) -> usize {
        match self {
            Self::Ints(v) => v.len(),
            Self::Reals(v) => v.len(),
            Self::Both(v) => v.len(),
        }
    }
    /// The results of all groups at once. Gives nothing if they need a closer look.
    fn column(&self, op: Op, counts: &[i64]) -> Option<Buffer> {
        if counts.is_empty() || self.len() != counts.len() || counts.contains(&0) {
            return None;
        }
        let mut fine = true;
        let column = match self {
            Self::Ints(all) if op == Op::Mean => {
                let all = all.iter().zip(counts);
                Buffer::Real(all.map(|(x, n)| *x as f64 / *n as f64).collect())
            }
            Self::Ints(all) => {
                let ints = all.iter().map(|x| {
                    fine &= i64::try_from(*x).is_ok();
                    *x as i64
                });
                Buffer::Int(ints.collect())
            }
            Self::Reals(all) => {
                let reals = all.iter().zip(counts).map(|([sum, lost], n)| {
                    let all = sum + lost;
                    let x = if op == Op::Mean { all / *n as f64 } else { all };
                    fine &= x.is_finite();
                    x
                });
                Buffer::Real(reals.collect())
            }
            Self::Both(_) => return None,
        };
        fine.then_some(column)
    }
    /// Adds the values of some rows, whose groups are `ids`. Without them there is one.
    fn add(&mut self, op: Op, ids: Option<&[u32]>, x: &Numbers, groups: usize) {
        fn each<T: Copy, X: Copy>(
            totals: &mut [T],
            ids: Option<&[u32]>,
            values: &[X],
            step: impl Fn(&mut T, X),
        ) {
            if let Some(ids) = ids {
                for (id, x) in ids.iter().zip(values) {
                    step(&mut totals[*id as usize], *x)
                }
            } else {
                let mut one = totals[0];
                values.iter().for_each(|x| step(&mut one, *x));
                totals[0] = one
            }
        }
        if self.len() == 0 && matches!(x, Numbers::Reals(_)) {
            *self = Self::Reals(vec![])
        }
        match (&mut *self, x) {
            (Self::Ints(all), Numbers::Ints(x)) => match op {
                Op::Min => {
                    all.resize(groups, i128::MAX);
                    each(all, ids, x, |all, x| *all = (*all).min(x.into()))
                }
                Op::Max => {
                    all.resize(groups, i128::MIN);
                    each(all, ids, x, |all, x| *all = (*all).max(x.into()))
                }
                _ => {
                    all.resize(groups, 0);
                    each(all, ids, x, |all, x| *all += i128::from(x))
                }
            },
            (Self::Reals(all), Numbers::Reals(x)) => match op {
                Op::Min => {
                    all.resize(groups, [f64::INFINITY, 0.]);
                    each(all, ids, x, |all, x| all[0] = all[0].min(x))
                }
                Op::Max => {
                    all.resize(groups, [f64::NEG_INFINITY, 0.]);
                    each(all, ids, x, |all, x| all[0] = all[0].max(x))
                }
                _ => {
                    all.resize(groups, [0.; 2]);
                    each(all, ids, x, add)
                }
            },
            (_, x) => {
                if !matches!(self, Self::Both(_)) {
                    *self = Self::Both((0..self.len()).map(|i| self.get(i)).collect())
                }
                let Self::Both(all) = self else {
                    unreachable!()
                };
                all.resize(groups, Total::default());
                match x {
                    Numbers::Ints(x) => {
                        each(all, ids, x, |all, x| all.add(op, Number::Int(x)));
                    }
                    Numbers::Reals(x) => {
                        each(all, ids, x, |all, x| all.add(op, Number::Real(x)));
                    }
                    Numbers::Both(x) => each(all, ids, x, |all, x| all.add(op, x)),
                }
            }
        }
    }
}

fn name(v: &Value) -> R<&str> {
    match v {
        Text(s) => Ok(s),
        _ => Err("expected column name".into()),
    }
}
struct Output {
    name: String,
    op: Op,
    /// Which of the totals.
    total: usize,
    /// Whether the sum of nothing is a whole number.
    integer: bool,
}
/// Totals of a table, which may come in parts.
#[derive(Default)]
pub struct Reduction {
    group: Vec<String>,
    index: Index,
    /// The keys of the groups when they have several.
    labels: Vec<List>,
    counts: Vec<i64>,
    output: Vec<Output>,
    /// Each with its input. A sum and a mean of the same column share one.
    totals: Vec<(Op, usize, Totals)>,
    inputs: Vec<String>,
    ids: Vec<u32>,
}
impl Reduction {
    fn configure(&mut self, df: &Frame, specs: &Buffer) -> R<()> {
        for spec in specs.iter() {
            let Value::Array(parts) = spec else {
                return Err("expected aggregation".into());
            };
            let parts = parts.iter().collect::<Vec<_>>();
            let [alias, fun, input] = parts.as_slice() else {
                return Err("expected aggregation triple".into());
            };
            let op = match name(fun)? {
                "count" => Op::Count,
                "sum" => Op::Sum,
                "mean" => Op::Mean,
                "min" => Op::Min,
                "max" => Op::Max,
                _ => return Err("unknown aggregation".into()),
            };
            let (mut total, mut integer) = (0, false);
            if op != Op::Count {
                let input = name(input)?;
                integer = matches!(df.col(input)?.as_ref(), Buffer::Int(_));
                let known = self.inputs.iter().position(|x| x == input);
                let input = known.unwrap_or_else(|| {
                    self.inputs.push(input.into());
                    self.inputs.len() - 1
                });
                let kind = if op == Op::Mean { Op::Sum } else { op };
                let known = self.totals.iter().position(|x| (x.0, x.1) == (kind, input));
                total = known.unwrap_or_else(|| {
                    self.totals.push((kind, input, Totals::Ints(vec![])));
                    self.totals.len() - 1
                });
            }
            self.output.push(Output {
                name: name(alias)?.into(),
                op,
                total,
                integer,
            })
        }
        if self.output.is_empty() {
            return Err("expected aggregation".into());
        }
        for key in &df.group {
            df.col(key)?;
        }
        self.group = df.group.clone();
        if self.group.is_empty() {
            self.counts.push(0)
        } else {
            self.index = Index::new(self.group.len())
        }
        if self.group.len() > 1 {
            self.labels = self.group.iter().map(|_| List::default()).collect()
        }
        Ok(())
    }
    pub fn append(&mut self, df: &Frame, specs: &Buffer, workers: usize) -> R<()> {
        // Numbers of so many rows stay in the memory next to a core.
        const PART: usize = if cfg!(test) { 50 } else { 1 << 16 };
        if self.output.is_empty() {
            self.configure(df, specs)?
        }
        let columns = |names: &[String]| {
            let all = names.iter().map(|k| df.col(k).map(Rc::as_ref));
            all.collect::<R<Vec<_>>>()
        };
        let group = columns(&self.group)?;
        let inputs = columns(&self.inputs)?;
        let mut seen: Vec<_> = group.iter().map(|_| Seen::default()).collect();
        for rows in Rows::of(df).parts(PART) {
            self.part(&group, &inputs, &rows, &mut seen, parallel::limit(workers))?
        }
        Ok(())
    }
    fn part(
        &mut self,
        group: &[&Buffer],
        inputs: &[&Buffer],
        rows: &Rows,
        seen: &mut [Seen],
        workers: usize,
    ) -> R<()> {
        let proper = group.is_empty() || self.index.add(group, rows, seen, &mut self.ids);
        let numbers: Option<Vec<_>> = inputs
            .iter()
            .take(if proper { usize::MAX } else { 0 })
            .map(|c| Numbers::new(c, rows))
            .collect();
        let (true, Some(numbers)) = (proper, numbers) else {
            // The error of the first row that has one.
            for i in rows.iter() {
                group.iter().try_for_each(|c| key(c, i).map(|_| ()))?;
                inputs.iter().try_for_each(|c| input(c, i).map(|_| ()))?
            }
            unreachable!("a row without an error")
        };
        let ids = (!group.is_empty()).then_some(&self.ids[..]);
        let mut groups = 1;
        if !group.is_empty() {
            groups = self.index.len();
            // Numbers are in the order of the rows, so a group is new when its number is next.
            if let Some(first) = self.labels.first() {
                let mut known = first.len();
                for (at, id) in self.ids.iter().enumerate() {
                    if *id as usize == known {
                        for (all, c) in self.labels.iter_mut().zip(group) {
                            all.push(key(c, rows.at(at))?)
                        }
                        known += 1
                    }
                }
            }
        }
        let counts = &mut self.counts;
        let mut count = || {
            counts.resize(groups, 0);
            match ids {
                Some(ids) => ids.iter().for_each(|id| counts[*id as usize] += 1),
                None => counts[0] += rows.len() as i64,
            }
        };
        let step = |(op, input, totals): &mut (Op, usize, Totals)| {
            totals.add(*op, ids, &numbers[*input], groups)
        };
        const LEAST: usize = if cfg!(test) { 20 } else { 1 << 14 };
        let workers = workers.min(self.totals.len());
        if workers < 2 || rows.len() < LEAST {
            count();
            self.totals.iter_mut().for_each(step);
            return Ok(());
        }
        // Counting takes less time than any total.
        let mut parts: Vec<(Option<_>, Vec<_>)> = (0..workers).map(|_| (None, vec![])).collect();
        for (i, total) in self.totals.iter_mut().enumerate() {
            parts[i % workers].1.push(total)
        }
        parts[workers - 1].0 = Some(count);
        parallel::jobs(parts, |(count, totals)| {
            if let Some(mut count) = count {
                count()
            }
            totals.into_iter().for_each(step)
        });
        Ok(())
    }
    /// The columns of the result.
    pub fn finish(self) -> R<Vec<(String, Rc<Buffer>)>> {
        let labels = if self.labels.is_empty() {
            self.index.columns.into_iter().map(|x| x.all).collect()
        } else {
            self.labels
        };
        let mut out: Vec<_> = self
            .group
            .into_iter()
            .zip(labels)
            .map(|(name, labels)| (name, Rc::new(labels.into())))
            .collect();
        for Output {
            name,
            op,
            total,
            integer,
        } in self.output
        {
            let known = match op {
                Op::Count if self.counts.is_empty() => None,
                Op::Count => Some(Buffer::Int(self.counts.clone())),
                _ => self.totals[total].2.column(op, &self.counts),
            };
            let column = match known {
                Some(column) => column,
                None => {
                    let values = self.counts.iter().enumerate().map(|(group, &count)| {
                        self.totals[total].2.get(group).finish(op, count, integer)
                    });
                    values.collect::<R<Vec<_>>>()?.into()
                }
            };
            out.push((name, Rc::new(column)))
        }
        Ok(out)
    }
}
#[cfg(test)]
pub mod tests {
    use super::*;
    /// Tables with all sorts of values.
    pub struct Random(pub u64);
    impl Random {
        pub fn next(&mut self, n: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % n
        }
        pub fn word(&mut self) -> Str {
            let some = ["", "a", "ข้อความ", "more than eight", "NA"];
            match self.next(9) {
                i if i < some.len() => some[i].into(),
                i => format!("w{}", i * self.next(20)).as_str().into(),
            }
        }
        pub fn int(&mut self, sort: usize) -> i64 {
            match (sort, self.next(60)) {
                (0, _) => self.next(7) as i64 - 3,
                (_, 0) => [i64::MIN, i64::MAX, -1, i64::MIN + 5, i64::MAX - 300][self.next(5)],
                (1, _) => self.next(9000) as i64 - 4000,
                _ => (self.next(1 << 30) as i64) << self.next(30),
            }
        }
        pub fn real(&mut self) -> f64 {
            match self.next(3) {
                0 => [0., -0., 0.1, -2.5, 1e300, -1e300, 1e-9][self.next(7)],
                _ => self.next(100_000) as f64 / 997.,
            }
        }
        /// Texts and missing values by their numbers.
        fn texts(all: &[Value]) -> Option<Buffer> {
            let mut words: Vec<Str> = vec![];
            let mut ids = vec![];
            for x in all {
                ids.push(match x {
                    Value::Missing => NO_TEXT,
                    Text(s) => {
                        words.push(s.clone());
                        words.iter().position(|x| x == s)? as u16
                    }
                    _ => return None,
                })
            }
            Some(Buffer::MaybeCategories(ids, Rc::new(words)))
        }
        /// Every kind of column. In some of them a few values are odd.
        fn column(&mut self, rows: usize) -> Rc<Buffer> {
            let (kind, sort) = (self.next(9), self.next(3));
            let (odd, gaps) = ([0, 0, 0, 200][self.next(4)], [0, 0, 0, 9][self.next(4)]);
            let mut words: Vec<_> = (0..1 + self.next(30)).map(|_| self.word()).collect();
            Rc::new(match kind {
                0 | 1 => Buffer::Int((0..rows).map(|_| self.int(sort)).collect()),
                2 if odd == 0 => Buffer::Real((0..rows).map(|_| self.real()).collect()),
                2 => {
                    let real = |r: &mut Self| [f64::NAN, r.real()][r.next(odd).min(1)];
                    Buffer::Real((0..rows).map(|_| real(self)).collect())
                }
                3 => {
                    // The same text can be there twice.
                    words.push(words[0].as_str().into());
                    let ids = (0..rows).map(|_| self.next(words.len()) as u16).collect();
                    Buffer::Categories(ids, Rc::new(words))
                }
                _ => {
                    let value = |_| {
                        if gaps > 0 && self.next(gaps) == 0 {
                            return Value::Missing;
                        }
                        if odd > 0 && self.next(odd) == 0 {
                            return match self.next(5) {
                                0 | 1 => Value::Missing,
                                2 => F64(f64::NAN),
                                3 => Value::F32(1.5),
                                _ => Value::Unit,
                            };
                        }
                        match (kind, self.next(3)) {
                            (4, _) | (5, 0) => Int(self.int(sort)),
                            (5 | 6, _) => F64(self.real()),
                            (7, _) => Value::Bool(self.next(2) == 0),
                            (_, 0) => Text(self.word()),
                            _ => Text(words[self.next(words.len())].clone()),
                        }
                    };
                    let all: Vec<_> = (0..rows).map(value).collect();
                    match (all.first(), self.next(4)) {
                        (_, 0) => Buffer::Mixed(all),
                        (Some(Text(_)), _) => Self::texts(&all).unwrap_or(Buffer::Mixed(all)),
                        _ => all.into(),
                    }
                }
            })
        }
        pub fn frame(&mut self, columns: usize, rows: usize) -> Frame {
            let all = (0..columns).map(|i| (format!("c{i}"), self.column(rows)));
            let columns = all.collect();
            let kept = match self.next(3) {
                0 => None,
                1 => {
                    let start = self.next(rows + 1);
                    Some(RowMap::Span(start..start + self.next(rows - start + 1)))
                }
                _ => {
                    let some = self.next(rows.max(1) * 2);
                    Some(RowMap::Ids(
                        (0..rows.min(some)).map(|_| self.next(rows)).collect(),
                    ))
                }
            };
            Frame {
                columns,
                rows: kept.map(Rc::new),
                group: vec![],
            }
        }
    }
    /// A value with its type and all its bits. There is one zero among keys.
    pub fn show(x: &Value) -> String {
        match x {
            F64(x) => format!("f{:x}", x.to_bits()),
            Text(s) => format!("{:?}", s.as_str()),
            x => format!("{} {x}", x.ty()),
        }
    }
    fn same(a: Key, b: Key) -> bool {
        match (a, b) {
            (Key::Int(a), Key::Int(b)) => a == b,
            (Key::Real(a), Key::Real(b)) => a == b,
            (Key::Text(a), Key::Text(b)) => a.as_str() == b.as_str(),
            (Key::Bool(a), Key::Bool(b)) => a == b,
            _ => false,
        }
    }
    const NAMES: [&str; 5] = ["count", "sum", "mean", "min", "max"];
    const OPS: [Op; 5] = [Op::Count, Op::Sum, Op::Mean, Op::Min, Op::Max];
    /// The same, row by row and without any table of keys.
    fn plain(df: &Frame, wanted: &[(usize, String)]) -> R<Vec<Vec<String>>> {
        let col = |name: &String| df.col(name).unwrap().as_ref();
        let group: Vec<_> = df.group.iter().map(col).collect();
        let mut firsts: Vec<usize> = vec![];
        let mut totals: Vec<Vec<(i64, Total)>> = vec![];
        if group.is_empty() {
            totals.push(vec![Default::default(); wanted.len()])
        }
        for i in df.indices() {
            let mut keys = vec![];
            for c in &group {
                keys.push(key(c, i)?)
            }
            let matches = |j: &usize| {
                let pairs = keys.iter().zip(&group);
                pairs.fold(true, |all, (a, c)| all && same(*a, key(c, *j).unwrap()))
            };
            let at = match firsts.iter().position(matches) {
                _ if group.is_empty() => 0,
                Some(at) => at,
                None => {
                    firsts.push(i);
                    totals.push(vec![Default::default(); wanted.len()]);
                    firsts.len() - 1
                }
            };
            for ((count, total), (op, name)) in totals[at].iter_mut().zip(wanted) {
                *count += 1;
                if *op > 0 {
                    total.add(OPS[*op], input(col(name), i)?)
                }
            }
        }
        let mut out: Vec<Vec<_>> = group
            .iter()
            .map(|c| firsts.iter().map(|i| show(&c.get(*i).unwrap())).collect())
            .collect();
        for (j, (op, name)) in wanted.iter().enumerate() {
            let integer = matches!(col(name), Buffer::Int(_));
            let finish = |all: &Vec<(i64, Total)>| {
                let (count, total) = all[j];
                match op {
                    0 => Ok(show(&Int(count))),
                    _ => total.finish(OPS[*op], count, integer).map(|x| show(&x)),
                }
            };
            out.push(totals.iter().map(finish).collect::<R<_>>()?)
        }
        Ok(out)
    }
    #[test]
    fn groups_match_a_plain_search() {
        let mut r = Random(3);
        let (mut fine, mut wrong) = (0, 0);
        for round in 0..4000 {
            let rows = [0, 1, 40, 49, 50, 51, 180, 400][r.next(8)];
            let mut df = r.frame(5, rows);
            let groups = r.next(4);
            for _ in 0..groups {
                let name = format!("c{}", r.next(5));
                if !df.group.contains(&name) {
                    df.group.push(name)
                }
            }
            let some = 1 + r.next(5);
            let wanted: Vec<_> = (0..some)
                .map(|_| (r.next(5), format!("c{}", r.next(5))))
                .collect();
            let spec = |(i, (op, name)): (usize, &(usize, String))| {
                let parts = [&format!("t{i}"), NAMES[*op], name].map(|s| Text(s.into()));
                Value::Array(Rc::new(Buffer::Mixed(parts.to_vec())))
            };
            let specs = Buffer::Mixed(wanted.iter().enumerate().map(spec).collect());
            let run = |parts: usize, workers: usize| -> R<Vec<Vec<String>>> {
                let mut all = Reduction::default();
                for rows in Rows::of(&df).parts(parts) {
                    let mut part = df.clone();
                    part.rows = Some(Rc::new(match rows {
                        Rows::Span(r) => RowMap::Span(r),
                        Rows::Ids(v) => RowMap::Ids(v.to_vec()),
                    }));
                    all.append(&part, &specs, workers)?
                }
                if df.len() == 0 {
                    all.append(&df, &specs, workers)?
                }
                let columns = all.finish()?.into_iter();
                Ok(columns
                    .map(|(_, c)| c.iter().map(|x| show(&x)).collect())
                    .collect())
            };
            let right = plain(&df, &wanted);
            assert_eq!(right, run(usize::MAX, 1), "{round}");
            assert_eq!(right, run(usize::MAX, 4), "{round}");
            assert_eq!(right, run(1 + r.next(90), 1), "{round}");
            *(if right.is_ok() { &mut fine } else { &mut wrong }) += 1
        }
        assert!(fine > 1000 && wrong > 500, "{fine} {wrong}")
    }
    #[test]
    fn joins_match_a_plain_search() {
        let mut r = Random(8);
        let (mut found, mut wrong) = (0, 0);
        for round in 0..4000 {
            let (rows, others) = (r.next(90), r.next(60));
            let (left, mut right) = (r.frame(3, rows), r.frame(3, others));
            // Mostly the same values on both sides, but not always the same kind of column.
            if rows > 0 && r.next(4) > 0 {
                let ids: Vec<_> = (0..others).map(|_| r.next(rows)).collect();
                let plain = r.next(3) == 0;
                for (a, b) in right.columns.iter_mut().zip(&left.columns) {
                    let all = ids.iter().map(|i| b.1.get(*i).unwrap()).collect();
                    a.1 = Rc::new(match plain {
                        true => Buffer::Mixed(all),
                        false => all.into(),
                    })
                }
            }
            let some = 1 + r.next(3);
            let keys = |df: &Frame| -> Vec<Rc<Buffer>> {
                df.columns[..some].iter().map(|x| x.1.clone()).collect()
            };
            let (a, b) = (keys(&left), keys(&right));
            /// The keys of a row, or none if one is missing.
            fn row(cols: &[Rc<Buffer>], i: usize) -> R<Option<Vec<Key<'_>>>> {
                let mut all = vec![];
                for c in cols {
                    if c.get(i) == Some(Value::Missing) {
                        return Ok(None);
                    }
                    all.push(key(c, i)?)
                }
                Ok(Some(all))
            }
            let plain = || -> R<Vec<Vec<usize>>> {
                let mut others = vec![];
                for i in right.indices() {
                    others.push((i, row(&b, i)?))
                }
                let mut out = vec![];
                for i in left.indices() {
                    let mine = row(&a, i)?;
                    let equal = |other: &Option<Vec<Key>>| match (&mine, other) {
                        (Some(a), Some(b)) => a.iter().zip(b).all(|(a, b)| same(*a, *b)),
                        _ => false,
                    };
                    let hits = others.iter().filter(|(_, x)| equal(x));
                    out.push(hits.map(|(i, _)| *i).collect())
                }
                Ok(out)
            };
            let quick = || -> R<Vec<Vec<usize>>> {
                fn refs(all: &[Rc<Buffer>]) -> Vec<&Buffer> {
                    all.iter().map(Rc::as_ref).collect()
                }
                let matches = Matches::new(&refs(&b), &Rows::of(&right))?;
                let ids = matches.find(&refs(&a), &Rows::of(&left))?;
                Ok(ids.iter().map(|id| matches.rows(*id).to_vec()).collect())
            };
            let right = plain();
            assert_eq!(right, quick(), "{round}");
            match right {
                Ok(all) => found += all.concat().len(),
                Err(_) => wrong += 1,
            }
        }
        assert!(found > 20_000 && wrong > 100, "{found} {wrong}")
    }
    #[test]
    fn numbers_of_keys_stay_the_same_while_the_table_grows() {
        let mut r = Random(5);
        for round in 0..300 {
            let (mut keys, mut plain) = (Keys::new(), Vec::<i64>::new());
            let (start, step) = (r.int(2), [1, -1, 2, 700, -3, 0][r.next(6)]);
            for i in 0..3000i64 {
                let x = match r.next(3) {
                    0 => start.wrapping_add(i * step),
                    1 => start.wrapping_add(r.next(5000) as i64),
                    _ if round % 2 == 0 => r.int(1),
                    _ => r.int(2),
                };
                let known = plain.iter().position(|y| *y == x);
                assert_eq!(keys.find(Key::Int(x)), known.map_or(NONE, |n| n as u32));
                if known.is_none() {
                    plain.push(x)
                }
                let n = known.unwrap_or(plain.len() - 1) as u32;
                assert_eq!(keys.add(Key::Int(x)), n, "{round} {x}");
                assert_eq!(keys.find(Key::Int(x)), n, "{round} {x}")
            }
        }
    }
}
