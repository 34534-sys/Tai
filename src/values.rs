type R<T> = Result<T, String>;
/// A built-in function that needs nothing but its arguments.
type Direct = fn(&[Value]) -> R<Value>;
// The layout is fixed, because machine code reads and writes values. Kinds before `String`
// are plain numbers. All others are a pointer to a block that starts with the number of
// its owners.
#[derive(Clone)]
#[repr(C, u8)]
enum Value {
    Int(i64),
    F64(f64),
    Bool(bool),
    F32(f32),
    Unit,
    Missing,
    String(Str),
    Array(Rc<Buffer>),
    Dict(Rc<Fields>),
    Struct(Struct),
    Model(Rc<nn::Network>),
    // Shared, because it is larger than any other and would make them all larger.
    Layer(Rc<nn::Kind>),
    Scan(Rc<Scan>),
    Frame(Rc<Frame>),
    Database(Rc<sqlite::Database>),
    Task(Rc<parallel::ReadTask>),
    Matrix(Rc<math::Matrix>),
    Tensor(Rc<tensor::Tensor>),
    Tracked(Rc<autograd::Node>),
    Function(Rc<Closure>),
    /// Shows what it holds to nobody.
    Secret(Rc<secret::Hidden>),
}
/// A function as a value.
struct Closure {
    /// What the program knows it by.
    name: Rc<str>,
    /// Where it was found the last time.
    at: std::cell::Cell<usize>,
    /// Its first arguments, taken from around it when it was made.
    taken: Vec<Value>,
}
impl PartialEq for Closure {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.taken == other.taken
    }
}
/// The name of a function in messages. One without a name has a number after the `#`.
/// A case of an `enum` has that in front.
fn called(name: &str) -> &str {
    let name = name.split_once('#').map_or(name, |(shown, _)| shown);
    name.split_once("::").map_or(name, |(_, case)| case)
}
// Tracking is execution metadata. Equality sees the same numeric value
// through tensor literals, aliases, frozen snapshots and nested arrays.
impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        use Value::*;
        match (self, other) {
            (Tracked(p), Tensor(t)) | (Tensor(t), Tracked(p)) => p.value() == *t,
            (Tracked(a), Tracked(b)) => a == b,
            (Tensor(a), Tensor(b)) => a == b,
            (Model(a), Model(b)) => Rc::ptr_eq(a, b),
            (Layer(a), Layer(b)) => a == b,
            (Missing, Missing) | (Unit, Unit) => true,
            (Scan(a), Scan(b)) => a == b,
            (Frame(a), Frame(b)) => a == b,
            (Database(a),Database(b))=>Rc::ptr_eq(a,b),
            (Task(a), Task(b)) => a == b,
            (Dict(a), Dict(b)) => a == b,
            (Struct(a), Struct(b)) => a == b,
            (F32(a), F32(b)) => a == b,
            (F64(a), F64(b)) => a == b,
            (Matrix(a), Matrix(b)) => a == b,
            (Int(a), Int(b)) => a == b,
            (Bool(a), Bool(b)) => a == b,
            (String(a), String(b)) => a == b,
            (Array(a), Array(b)) => a == b,
            (Function(a), Function(b)) => a == b,
            (Secret(a), Secret(b)) => a == b,
            _ => false,
        }
    }
}
// Homogeneous vectors own just their lanes. A mixed update widens storage once, without
// changing the type of any existing element. In those called `Maybe` values may be missing:
// `NO_INT`, `NO_REAL` or `NO_TEXT` is in their place, and an array that holds this number
// itself is a mixed one.
// Machine code knows the order. It reads whole numbers from the first two kinds in the same
// way, and decimals from the last two.
#[repr(C, u8)]
enum Buffer {
    Int(Vec<i64>),
    MaybeInt(Vec<i64>),
    Mixed(Vec<Value>),
    Categories(Vec<u16>, Rc<Vec<Str>>),
    MaybeCategories(Vec<u16>, Rc<Vec<Str>>),
    Bool(Vec<bool>),
    Real(Vec<f64>),
    MaybeReal(Vec<f64>),
}
const NO_INT: i64 = i64::MIN;
/// Not a number, with bits that no calculation gives.
const NO_REAL: f64 = f64::from_bits(0x7ff8_0000_0000_07a2);
const NO_TEXT: u16 = u16::MAX;
/// Whether a decimal stands for a missing one.
#[inline(always)]
fn no_real(x: f64) -> bool {
    x.to_bits() == NO_REAL.to_bits()
}
/// Another array with the same kind of storage. `$v` is what it holds, for the new values.
macro_rules! stored_alike {
    ($array:expr, $v:ident => $new:expr) => {
        match $array {
            Self::Int($v) => Self::Int($new),
            Self::Real($v) => Self::Real($new),
            Self::Mixed($v) => Self::Mixed($new),
            Self::Categories($v, dict) => Self::Categories($new, dict.clone()),
            Self::Bool($v) => Self::Bool($new),
            Self::MaybeInt($v) => Self::MaybeInt($new),
            Self::MaybeReal($v) => Self::MaybeReal($new),
            Self::MaybeCategories($v, dict) => Self::MaybeCategories($new, dict.clone()),
        }
    };
}
impl Clone for Buffer {
    fn clone(&self) -> Self {
        note_copy(self.bytes(self.len()));
        stored_alike!(self, v => v.clone())
    }
}
impl PartialEq for Buffer {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) | (Self::MaybeInt(a), Self::MaybeInt(b)) => a == b,
            (Self::Real(a), Self::Real(b)) => a == b,
            (Self::Mixed(a), Self::Mixed(b)) => a == b,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            _ => self.len() == other.len() && self.iter().eq(other.iter()),
        }
    }
}
impl From<Vec<Value>> for Buffer {
    fn from(v: Vec<Value>) -> Self {
        fn all<T>(v: &[Value], one: impl Fn(&Value) -> Option<T>) -> Option<Vec<T>> {
            let mut out = Vec::with_capacity(v.len());
            for x in v {
                out.push(one(x)?)
            }
            Some(out)
        }
        let there = v.iter().find(|x| !matches!(x, Value::Missing));
        // Only looks for gaps when they are the reason that a plain vector is not enough.
        let known = match there {
            Some(Value::Int(_)) => all(&v, |x| match x {
                Value::Int(x) => Some(*x),
                _ => None,
            })
            .map(Self::Int)
            .or_else(|| {
                let some = all(&v, |x| match x {
                    Value::Int(x) if *x != NO_INT => Some(*x),
                    Value::Missing => Some(NO_INT),
                    _ => None,
                });
                some.map(Self::MaybeInt)
            }),
            Some(Value::F64(_)) => all(&v, |x| match x {
                Value::F64(x) => Some(*x),
                _ => None,
            })
            .map(Self::Real)
            .or_else(|| {
                let some = all(&v, |x| match x {
                    Value::F64(x) if !no_real(*x) => Some(*x),
                    Value::Missing => Some(NO_REAL),
                    _ => None,
                });
                some.map(Self::MaybeReal)
            }),
            Some(Value::Bool(_)) => all(&v, |x| match x {
                Value::Bool(x) => Some(*x),
                _ => None,
            })
            .map(Self::Bool),
            _ => None,
        };
        known.unwrap_or(Self::Mixed(v))
    }
}
impl Buffer {
    fn len(&self) -> usize {
        match self {
            Self::Int(v) | Self::MaybeInt(v) => v.len(),
            Self::Real(v) | Self::MaybeReal(v) => v.len(),
            Self::Mixed(v) => v.len(),
            Self::Categories(ids, _) | Self::MaybeCategories(ids, _) => ids.len(),
            Self::Bool(v) => v.len(),
        }
    }
    fn get(&self, i: usize) -> Option<Value> {
        match self {
            Self::Int(v) => v.get(i).copied().map(Value::Int),
            Self::Real(v) => v.get(i).copied().map(Value::F64),
            Self::Mixed(v) => v.get(i).cloned(),
            Self::Categories(ids, dict) => ids
                .get(i)
                .map(|&id| Value::String(dict[id as usize].clone())),
            Self::Bool(v) => v.get(i).copied().map(Value::Bool),
            Self::MaybeInt(v) => v.get(i).map(|&x| match x {
                NO_INT => Value::Missing,
                x => Value::Int(x),
            }),
            Self::MaybeReal(v) => v.get(i).map(|&x| match no_real(x) {
                true => Value::Missing,
                false => Value::F64(x),
            }),
            Self::MaybeCategories(ids, dict) => ids.get(i).map(|&id| match id {
                NO_TEXT => Value::Missing,
                id => Value::String(dict[id as usize].clone()),
            }),
        }
    }
    /// Whether the value in this place is missing.
    fn lacks(&self, i: usize) -> bool {
        match self {
            Self::Int(_) | Self::Real(_) | Self::Categories(..) | Self::Bool(_) => false,
            Self::Mixed(v) => matches!(v[i], Value::Missing),
            Self::MaybeInt(v) => v[i] == NO_INT,
            Self::MaybeReal(v) => no_real(v[i]),
            Self::MaybeCategories(ids, _) => ids[i] == NO_TEXT,
        }
    }
    /// Whether nothing is missing. Those that hold any values say no.
    fn complete(&self) -> bool {
        match self {
            Self::Int(_) | Self::Real(_) | Self::Categories(..) | Self::Bool(_) => true,
            Self::Mixed(_) => false,
            Self::MaybeInt(v) => !v.contains(&NO_INT),
            Self::MaybeReal(v) => !v.iter().any(|x| no_real(*x)),
            Self::MaybeCategories(ids, _) => !ids.contains(&NO_TEXT),
        }
    }
    /// The values in some places, stored the same way.
    fn pick(&self, places: impl Iterator<Item = usize>) -> Self {
        fn from<T: Clone>(v: &[T], places: impl Iterator<Item = usize>) -> Vec<T> {
            places.map(|i| v[i].clone()).collect()
        }
        stored_alike!(self, v => from(v, places))
    }
    /// The values from one place to another, stored the same way.
    fn part(&self, places: std::ops::Range<usize>) -> Self {
        note_copy(self.bytes(places.len()));
        stored_alike!(self, v => v[places].to_vec())
    }
    /// The size of so many of its values.
    fn bytes(&self, count: usize) -> usize {
        count
            * match self {
                Self::Int(_) | Self::Real(_) | Self::MaybeInt(_) | Self::MaybeReal(_) => 8,
                // Counting one more owner of each takes as long as copying it.
                Self::Mixed(_) => 32,
                Self::Categories(..) | Self::MaybeCategories(..) => 2,
                Self::Bool(_) => 1,
            }
    }
    /// Only keeps the values from one place to another.
    fn keep(&mut self, places: std::ops::Range<usize>) {
        fn only<T>(v: &mut Vec<T>, places: std::ops::Range<usize>) {
            v.truncate(places.end);
            if !pool::skip(v, places.start) {
                v.drain(..places.start);
            }
            // Memory for many more would stay with a few for as long as they are there.
            if v.len() < v.capacity() / 4 {
                v.shrink_to_fit()
            }
        }
        match self {
            Self::Int(v) | Self::MaybeInt(v) => only(v, places),
            Self::Real(v) | Self::MaybeReal(v) => only(v, places),
            Self::Mixed(v) => only(v, places),
            Self::Categories(v, _) | Self::MaybeCategories(v, _) => only(v, places),
            Self::Bool(v) => only(v, places),
        }
    }
    fn iter(&self) -> impl ExactSizeIterator<Item = Value> + '_ {
        (0..self.len()).map(|i| self.get(i).unwrap())
    }
    fn sum(&self) -> R<f64> {
        let total: f64 = match self {
            Self::Int(v) => v.iter().map(|&x| x as f64).sum(),
            Self::Real(v) => v.iter().sum(),
            Self::Mixed(v) => v.iter().map(Value::num).sum::<R<f64>>()?,
            _ => self.iter().map(|x| x.num()).sum::<R<f64>>()?,
        };
        // Rust sums nothing to -0, which would print as such.
        Ok(total + 0.)
    }
    fn copy<T: Clone>(v: &[T], room: usize) -> Vec<T> {
        let mut new = Vec::with_capacity(room);
        new.extend_from_slice(v);
        new
    }
    /// The array without other owners. A copy gets room for so many more values, which would
    /// move all of it again otherwise.
    fn own(items: &mut Rc<Self>, more: usize) -> &mut Self {
        if Rc::get_mut(items).is_none() {
            let room = items.len() + more;
            note_copy(items.bytes(room));
            *items = Rc::new(stored_alike!(&**items, v => Self::copy(v, room)))
        }
        Rc::get_mut(items).expect("it has one owner now")
    }
    fn write(items: &mut Rc<Self>, index: Option<usize>, value: &Value) {
        fn put<T>(v: &mut Vec<T>, index: Option<usize>, x: T) {
            if let Some(i) = index {
                v[i] = x
            } else {
                v.push(x)
            }
        }
        // Widen directly from the original even when another binding owns it.
        // Detaching before this step would allocate a redundant numeric copy.
        if items.len() == 0 {
            let first = match value {
                Value::Int(x) => Some(Self::Int(vec![*x])),
                Value::F64(x) => Some(Self::Real(vec![*x])),
                Value::Bool(x) => Some(Self::Bool(vec![*x])),
                _ => None,
            };
            if let Some(first) = first {
                *items = Rc::new(first);
                return;
            }
        }
        let fits = match (items.as_ref(), value) {
            (Self::Int(_), Value::Int(_))
            | (Self::Real(_), Value::F64(_))
            | (Self::Mixed(_), _)
            | (Self::Bool(_), Value::Bool(_))
            | (Self::MaybeInt(_) | Self::MaybeReal(_), Value::Missing) => true,
            (Self::MaybeInt(_), Value::Int(x)) => *x != NO_INT,
            (Self::MaybeReal(_), Value::F64(x)) => !no_real(*x),
            _ => false,
        };
        let more = usize::from(index.is_none());
        if !fits {
            let room = items.len() + more;
            *items = Rc::new(match (items.as_ref(), value) {
                (Self::Int(v), Value::Missing) if !v.contains(&NO_INT) => {
                    Self::MaybeInt(Self::copy(v, room))
                }
                (Self::Real(v), Value::Missing) if !v.iter().any(|x| no_real(*x)) => {
                    Self::MaybeReal(Self::copy(v, room))
                }
                _ => {
                    let mut v = Vec::with_capacity(room);
                    v.extend(items.iter());
                    Self::Mixed(v)
                }
            })
        }
        match (Self::own(items, more), value) {
            (Self::Int(v) | Self::MaybeInt(v), Value::Int(x)) => put(v, index, *x),
            (Self::Real(v) | Self::MaybeReal(v), Value::F64(x)) => put(v, index, *x),
            (Self::Mixed(v), x) => put(v, index, x.clone()),
            (Self::Bool(v), Value::Bool(x)) => put(v, index, *x),
            (Self::MaybeInt(v), _) => put(v, index, NO_INT),
            (Self::MaybeReal(v), _) => put(v, index, NO_REAL),
            _ => unreachable!(),
        }
    }
}

#[derive(Clone)]
struct Scan {
    path: Str,
    schema: Fields,
    steps: Vec<(String, Vec<Value>)>,
}
impl PartialEq for Scan {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path && self.schema == other.schema && self.steps == other.steps
    }
}
// A contiguous selection keeps source indices without a per-row allocation.
enum RowMap {
    Span(std::ops::Range<usize>),
    Ids(Vec<usize>),
}
impl RowMap {
    fn len(&self) -> usize {
        match self {Self::Span(r)=>r.len(), Self::Ids(v)=>v.len()}
    }
    fn at(&self, pos:usize)->usize {
        match self {Self::Span(r)=>r.start+pos, Self::Ids(v)=>v[pos]}
    }
}
#[derive(Clone)]
struct Frame {
    columns: Vec<(String, Rc<Buffer>)>,
    rows: Option<Rc<RowMap>>,
    group: Vec<String>,
}
impl PartialEq for Frame {
    fn eq(&self, other: &Self) -> bool {
        self.group == other.group
            && self.len() == other.len()
            && self.columns.len() == other.columns.len()
            && self
                .columns
                .iter()
                .zip(&other.columns)
                .all(|((x, a), (y, b))| {
                    x == y
                        && self
                            .indices()
                            .zip(other.indices())
                            .all(|(i, j)| a.get(i) == b.get(j))
                })
    }
}
impl Frame {
    fn len(&self) -> usize {
        self.rows.as_ref().map_or_else(
            || self.columns.first().map_or(0, |c| c.1.len()),
            |x| x.len(),
        )
    }
    fn indices(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        (0..self.len()).map(|i| self.rows.as_ref().map_or(i, |r| r.at(i)))
    }
    fn col(&self, key: &str) -> R<&Rc<Buffer>> {
        self.columns
            .iter()
            .find(|c| c.0 == key)
            .map(|c| &c.1)
            .ok_or_else(|| self.lacks(key))
    }
    /// A wrong name is most often a typing mistake, so this shows the right ones.
    #[cold]
    fn lacks(&self, key: &str) -> String {
        const MOST: usize = 12;
        let names = self.columns.iter().map(|c| c.0.as_str());
        let mut names = names.take(MOST).collect::<Vec<_>>().join(", ");
        if self.columns.len() > MOST {
            names += ", ..."
        }
        format!("missing column '{key}', the table has {names}")
    }
    fn sum_column(&self,key:&str)->R<Value>{
        let c=self.col(key)?;
        let total:f64=match (self.rows.as_deref(),c.as_ref()){
            (None,_)=>c.sum()?,
            (Some(RowMap::Span(r)),Buffer::Int(v))=>v[r.clone()].iter().map(|&x|x as f64).sum(),
            (Some(RowMap::Span(r)),Buffer::Real(v))=>v[r.clone()].iter().sum(),
            (_,Buffer::Int(v))=>self.indices().map(|i|v[i] as f64).sum(),
            (_,Buffer::Real(v))=>self.indices().map(|i|v[i]).sum(),
            _=>self.indices().map(|i|c.get(i).unwrap().num()).sum::<R<f64>>()?,
        };
        Ok(Value::F64(total + 0.))
    }
    fn extract(&self, key: &str) -> R<Value> {
        let c = self.col(key)?;
        if self.rows.is_none() {
            return Ok(Value::Array(c.clone()));
        }
        Ok(Value::Array(Rc::new(c.pick(self.indices()))))
    }
}
impl std::fmt::Display for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DataFrame ({} x {})", self.len(), self.columns.len())?;
        for (i, (key, _)) in self.columns.iter().enumerate() {
            write!(f, "{}{key}", if i == 0 { "\n" } else { "\t" })?;
        }
        for row in self.indices().take(10) {
            for (i, (_, c)) in self.columns.iter().enumerate() {
                write!(
                    f,
                    "{}{}",
                    if i == 0 { "\n" } else { "\t" },
                    c.get(row).unwrap()
                )?;
            }
        }
        if self.len() > 10 {
            write!(f, "\n... {} more rows", self.len() - 10)?;
        }
        Ok(())
    }
}

fn collection(t: &str) -> (&str, &str) {
    if let Some((base, inner)) = t.split_once('<') {
        (base, inner.trim_end_matches('>'))
    } else {
        (t, "")
    }
}
impl Value {
    fn ty(&self) -> &str {
        match self {
            Self::Database(_)=>"Database",
            Self::Task(_) => "ReadTask",
            Self::Dict(_) => "Dict",
            Self::Struct(x) => x.shape().kind,
            Self::F32(_) => "Float32",
            Self::F64(_) => "Float64",
            Self::Matrix(_) => "Matrix",
            Self::Model(_) => "Model",
            Self::Layer(_) => "Layer",
            Self::Tensor(_) | Self::Tracked(_) => "Tensor",
            Self::Int(_) => "Int",
            Self::String(_) => "String",
            Self::Array(_) => "Array",
            Self::Bool(_) => "Bool",
            Self::Scan(_) => "CsvScan",
            Self::Frame(_) => "DataFrame",
            Self::Missing => "Missing",
            Self::Unit => "Unit",
            Self::Function(_) => "fn",
            Self::Secret(_) => "Secret",
        }
    }
    fn check(&self, t: &str) -> R<()> {
        if t.is_empty() || t == self.ty() {
            return Ok(());
        }
        // Only `match` asks for a case.
        if let Self::Struct(x) = self
            && x.shape().name == t
        {
            return Ok(());
        }
        let (base, elem) = collection(t);
        if base == self.ty() && !elem.is_empty() {
            match self {
                Self::Array(items) => {
                    if matches!(
                        (items.as_ref(), elem),
                        (Buffer::Int(_), "Int")
                            | (Buffer::Real(_), "Float64")
                            | (Buffer::Bool(_), "Bool")
                    ) {
                        return Ok(());
                    }
                    for x in items.iter() {
                        x.check(elem)?
                    }
                }
                Self::Dict(d) => {
                    // The first one in the order of the names is reported.
                    if d.unordered().iter().any(|(_, x)| x.check(elem).is_err()) {
                        for (_, x) in d.iter() {
                            x.check(elem)?
                        }
                    }
                }
                _ => return Err(format!("invalid collection {t}")),
            }
        }
        if base == self.ty() {
            Ok(())
        } else {
            Err(format!("expected {t}, got {}", self.ty()))
        }
    }
    fn int(&self) -> R<i64> {
        if let Self::Int(x) = self {
            Ok(*x)
        } else {
            Err(self.unexpected("Int"))
        }
    }
    #[cold]
    fn unexpected(&self, wanted: &str) -> String {
        format!("expected {wanted}, got {}", self.ty())
    }
    fn is_number(&self) -> bool {
        matches!(self, Self::Int(_) | Self::F32(_) | Self::F64(_))
    }
    // Names the operand to fix. Joining text needs text on both sides.
    #[cold]
    fn wrong_operand(op: &str, a: &Value, b: &Value) -> String {
        match (op, a, b) {
            ("+", Self::String(_), other) | ("+", other, Self::String(_)) => {
                other.unexpected("String")
            }
            _ => if a.is_number() { b } else { a }.unexpected("number"),
        }
    }
    fn show(&self) -> String {
        self.to_string()
    }
    fn binary(self, op: &str, b: Value) -> R<Value> {
        use Value::*;
        // First, because most operators in a program are these.
        if let (Int(a), Int(b)) = (&self, &b) {
            return integers(*a, op, *b);
        }
        if matches!(self, Tracked(_)) || matches!(b, Tracked(_)) {
            return autograd::call(op, &[self, b], 0);
        }
        if matches!(self, Tensor(_)) || matches!(b, Tensor(_)) {
            return tensor::binary(&self, op, &b, 1);
        }
        if matches!(self, F32(_) | F64(_)) || matches!(b, F32(_) | F64(_)) {
            return math::binary(&self, op, &b);
        }
        match op {
            "==" => return Ok(Bool(self == b)),
            "!=" => return Ok(Bool(self != b)),
            "+" => {
                if let (String(a), String(b)) = (&self, &b) {
                    if b.is_empty() {
                        return Ok(self);
                    }
                    if a.is_empty() {
                        return Ok(Value::String(b.clone()));
                    }
                    return Ok(String(Str::of(&[a, b])));
                }
            }
            _ => (),
        }
        Err(Self::wrong_operand(op, &self, &b))
    }
}
// Bytes instead of text, so that comparing takes no call.
#[inline(always)]
fn integers(a: i64, op: &str, b: i64) -> R<Value> {
    use Value::{Bool, Int};
    Ok(Int(match op.as_bytes() {
        b"==" => return Ok(Bool(a == b)),
        b"!=" => return Ok(Bool(a != b)),
        b"<" => return Ok(Bool(a < b)),
        b">" => return Ok(Bool(a > b)),
        b"<=" => return Ok(Bool(a <= b)),
        b">=" => return Ok(Bool(a >= b)),
        b"+" => a.checked_add(b),
        b"-" => a.checked_sub(b),
        b"*" => a.checked_mul(b),
        b"/" | b"%" if b == 0 => return Err("division by zero".into()),
        b"/" => a.checked_div(b),
        _ => a.checked_rem(b),
    }
    .ok_or("integer overflow")?))
}
/// The program must look at the case first.
fn no_field(ty: &str, key: &str) -> String {
    format!("{ty} is an enum, so ask for its case with match before you read {key}")
}
fn field(a: &Value, key: &str) -> R<Value> {
    match a {
        Value::Frame(df) => df.extract(key),
        Value::Struct(s) if s.shape().is_case() => Err(no_field(a.ty(), key)),
        Value::Dict(_) | Value::Struct(_) => {
            let x = a.part(key).cloned();
            x.ok_or_else(|| format!("missing field {key}"))
        }
        _ => Err("expected struct or Dict".into()),
    }
}
fn index(a: &Value, key: &Value) -> R<Value> {
    if let Value::Frame(df) = a {
        let Value::String(key) = key else {
            return Err("expected column name".into());
        };
        return df.extract(key);
    }
    if a.is_case() {
        return Err(format!("cannot index {}", a.ty()));
    }
    if let Value::Dict(_) | Value::Struct(_) = a {
        let Value::String(k) = key else {
            return Err("expected string key".into());
        };
        let x = a.part(k).cloned();
        return x.ok_or_else(|| format!("missing key {k}"));
    }
    let i = key.int()? as usize;
    match a {
        Value::Array(v) => v.get(i),
        Value::String(s) => s.letter(i).map(Value::String),
        _ => return Err("expected Array or String".into()),
    }
    .ok_or_else(|| "index out of bounds".into())
}
fn dict(fields: Fields) -> Value {
    Value::Dict(Rc::new(fields))
}
impl Value {
    /// Whether it is a value of an `enum`.
    fn is_case(&self) -> bool {
        matches!(self, Self::Struct(s) if s.shape().is_case())
    }
    /// The value of a name in a Dict or struct.
    fn part(&self, name: &str) -> Option<&Value> {
        match self {
            Self::Dict(d) => d.get(name),
            Self::Struct(s) if !s.shape().is_case() => s.get(name),
            _ => None,
        }
    }
    /// The names and values of a Dict or struct, in the order of the names.
    fn parts(&self) -> Option<impl Iterator<Item = (&str, &Value)>> {
        let (dict, own) = match self {
            Self::Dict(d) => (Some(d), None),
            Self::Struct(s) => (None, Some(s)),
            _ => return None,
        };
        let dict = dict.into_iter().flat_map(|d| d.iter());
        let own = own.into_iter().flat_map(Struct::iter);
        Some(dict.map(|(k, x)| (&**k, x)).chain(own))
    }
}
impl Vm {
    fn standard(&mut self, n: &str, v: &[Value]) -> R<Value> {
        if metal::FUNCTIONS.contains(&n) {
            return metal::call(n, v);
        }
        if math::BUILTINS.contains(&n) || math::TRAINING.contains(&n) {
            return self.builtin(n, v);
        }
        match basic(n) {
            Some(f) => f(v),
            None => Err(format!("unknown function '{n}'")),
        }
    }
}
/// The function itself, for a place that calls it often.
fn basic(n: &str) -> Option<Direct> {
    Some(match n {
        "print" => print,
        "len" => length,
        "has" => has,
        "put" => |v| changed("put", v),
        "push" => |v| changed("push", v),
        "set_at" => |v| changed("set_at", v),
        SET_ITEM => |v| changed(SET_ITEM, v),
        "$pairs" => pairs,
        "$key" => pair_key,
        "$value" => pair_value,
        "$is" => is_case,
        "$part" => part_of_case,
        "$missed" => missed,
        _ => return None,
    })
}
fn print(v: &[Value]) -> R<Value> {
    print_values(v).map_err(|e| e.to_string())?;
    Ok(Value::Unit)
}
// What a loop with two names does. An Array gives its items, a Dict its names from a to z.
fn pairs(v: &[Value]) -> R<Value> {
    match v {
        [Value::Array(_)] => Ok(v[0].clone()),
        [x @ Value::Dict(d)] => {
            let names = x.parts().into_iter().flatten();
            let mut all = Vec::with_capacity(d.len());
            all.extend(names.map(|(k, _)| Value::String(k.into())));
            Ok(Value::Array(Rc::new(all.into())))
        }
        [x] => Err(x.unexpected("Array")),
        _ => Err("invalid arguments to for".into()),
    }
}
fn pair_key(v: &[Value]) -> R<Value> {
    match v {
        [Value::Dict(_), name, _] => Ok(name.clone()),
        [_, _, place] => Ok(place.clone()),
        _ => Err("invalid arguments to for".into()),
    }
}
fn pair_value(v: &[Value]) -> R<Value> {
    match v {
        [x @ Value::Dict(_), Value::String(name)] => {
            let known = x.part(name).cloned();
            known.ok_or_else(|| format!("missing key {name}"))
        }
        [_, item] => Ok(item.clone()),
        _ => Err("invalid arguments to for".into()),
    }
}
// What `match` does. A value that has nothing to do with the cases is a mistake.
fn is_case(v: &[Value]) -> R<Value> {
    let [x, Value::String(case)] = v else {
        return Err("invalid arguments to match".into());
    };
    if let Value::Struct(s) = x
        && s.shape().name == case.as_str()
    {
        return Ok(Value::Bool(true));
    }
    let of = case.split_once("::").map_or("", |(of, _)| of);
    match x.ty() == of {
        true => Ok(Value::Bool(false)),
        false => Err(x.unexpected(of)),
    }
}
fn part_of_case(v: &[Value]) -> R<Value> {
    match v {
        [Value::Struct(s), Value::String(key)] => {
            let x = s.get(key).cloned();
            x.ok_or_else(|| format!("missing field {key}"))
        }
        _ => Err("invalid arguments to match".into()),
    }
}
fn missed(v: &[Value]) -> R<Value> {
    let x = v.first().map(Value::to_string);
    Err(format!("match has no case for {}", x.unwrap_or_default()))
}
fn length(v: &[Value]) -> R<Value> {
    match v {
        [x] => Ok(Value::Int(count(x)?)),
        _ => Err("len expects one Array or String".into()),
    }
}
fn count(x: &Value) -> R<i64> {
    let count = match x {
        Value::String(s) => s.count(),
        Value::Array(a) => a.len(),
        Value::Dict(d) => d.len(),
        Value::Struct(s) if !s.shape().is_case() => s.values().len(),
        Value::Frame(df) => df.len(),
        x => return Err(format!("len cannot accept {}", x.ty())),
    };
    Ok(count as i64)
}
fn has(v: &[Value]) -> R<Value> {
    match v {
        [x, key] => Ok(Value::Bool(holds(x, key)?)),
        _ => Err("invalid dictionary arguments".into()),
    }
}
/// Whether a Dict or struct has a name.
fn holds(x: &Value, key: &Value) -> R<bool> {
    match (x, key) {
        (Value::Dict(_) | Value::Struct(_), Value::String(key)) if !x.is_case() => Ok(x.part(key).is_some()),
        _ => Err("invalid dictionary arguments".into()),
    }
}
/// What `xs[i] = v` does, which no program can write as a name. The place says whether it is
/// for an Array or a Dict.
pub const SET_ITEM: &str = "[]=";
/// The function that does it for a place of this type.
pub fn item_change(place: &str) -> &'static str {
    if place == "String" { "put" } else { "set_at" }
}
fn changed(n: &str, v: &[Value]) -> R<Value> {
    match v {
        [first, rest @ ..] => {
            let mut result = first.clone();
            result.update(n, rest)?;
            Ok(result)
        }
        [] if n == "put" => Err("invalid dictionary arguments".into()),
        [] => Err(format!("unknown function '{n}'")),
    }
}

// Validate before detaching shared storage. Evaluating operands before mutation
// is essential for expressions like a = push(a, a[0]).
impl Value {
    fn update(&mut self, op: &str, args: &[Value]) -> R<()> {
        match (op, self, args) {
            ("put", Self::Dict(fields), [Self::String(key), value]) => {
                let fields = Rc::make_mut(fields);
                fields.put(key, value.clone(), || key.as_str().into());
            }
            ("push", Self::Array(items), [v]) => Buffer::write(items, None, v),
            ("set_at", Self::Array(items), [Self::Int(i), v]) => {
                let i = *i as usize;
                if i >= items.len() {
                    return Err("index out of bounds".into());
                }
                Buffer::write(items, Some(i), v)
            }
            (SET_ITEM, old, [at, _]) => return old.update(item_change(at.ty()), args),
            ("+", Self::String(s), [Self::String(t)]) => s.push_str(t),
            ("+", old @ Self::String(_), [x]) => return Err(Self::wrong_operand(op, old, x)),
            _ => return Err(format!("invalid arguments to {op}")),
        }
        Ok(())
    }
}
// Debug shows the type beside the printed form, so literals of different types stay distinct.
impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}({self})", self.ty())
    }
}
impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(_)=>f.write_str("<Database>"),
            Self::Task(_) => f.write_str("<ReadTask>"),
            Self::Struct(x) if x.shape().is_case() => {
                f.write_str(called(x.shape().name))?;
                for (i, x) in x.values().iter().enumerate() {
                    f.write_str(if i == 0 { "(" } else { ", " })?;
                    x.fmt(f)?
                }
                f.write_str(if x.values().is_empty() { "" } else { ")" })
            }
            Self::Dict(_) | Self::Struct(_) => {
                write!(f, "{}{{", self.ty())?;
                for (i, (key, val)) in self.parts().into_iter().flatten().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{key}: {val}")?;
                }
                f.write_str("}")
            }
            Self::F32(x) => x.fmt(f),
            Self::F64(x) => match Decimal::new(*x, false) {
                Some(x) => f.write_str(x.as_str()),
                None => x.fmt(f),
            },
            Self::Int(x) => x.fmt(f),
            Self::Bool(x) => x.fmt(f),
            Self::String(x) => f.write_str(x),
            Self::Scan(x) => write!(f, "CsvScan({:?}, {} steps)", x.path, x.steps.len()),
            Self::Frame(x) => x.fmt(f),
            Self::Missing => f.write_str("NA"),
            Self::Unit => f.write_str("()"),
            Self::Secret(_) => f.write_str("<Secret>"),
            Self::Function(x) => match x.name.split_once('#') {
                Some((shown, _)) => f.write_str(shown),
                None => write!(f, "fn {}", called(&x.name)),
            },
            Self::Model(m) => write!(f, "{m}"),
            Self::Layer(k) => write!(f, "{k:?}"),
            Self::Tensor(t) => write!(f, "{t}"),
            Self::Tracked(t) => write!(f, "{}", t.value()),
            Self::Matrix(m) => write!(f, "Matrix({} x {})", m.rows, m.cols),
            Self::Array(xs) => {
                f.write_str("[")?;
                for (i, v) in xs.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    v.fmt(f)?;
                }
                f.write_str("]")
            }
        }
    }
}
#[cfg(test)]
mod values_tests {
    use super::*;
    // However an array stores its values, they are the ones that were put in.
    #[test]
    fn arrays_keep_what_is_put_in() {
        let mut seed = 9u64;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        fn show(all: impl Iterator<Item = Value>) -> Vec<String> {
            let one = |x: Value| match x {
                Value::F64(x) => format!("{:x}", x.to_bits()),
                x => format!("{x:?}"),
            };
            all.map(one).collect()
        }
        let mut kinds = [0; 8];
        for _ in 0..20_000 {
            // Mostly of one sort, and now and then something else.
            let (sort, odd) = (next(4), [0, 0, 6, 60][next(4)]);
            let mut value = || match (if odd > 0 && next(odd) == 0 { 4 } else { sort }, next(9)) {
                (0, x) => Value::Int(x as i64),
                (1, x) => Value::F64(x as f64 / 2.),
                (2, x) => Value::Bool(x > 4),
                (3, x) => Value::String(["a", "", "ข้อความยาวกว่านั้น"][x % 3].into()),
                (_, 0) => Value::Int(NO_INT),
                (_, 1) => Value::F64(NO_REAL),
                (_, 2) => Value::F64(f64::NAN),
                (_, 3) => Value::Int(7),
                (_, 4) => Value::F64(-0.),
                _ => Value::Missing,
            };
            let mut plain: Vec<_> = (0..[0, 1, 5][sort % 3]).map(|_| value()).collect();
            let mut ours = Rc::new(Buffer::from(plain.clone()));
            let shared = ours.clone();
            let before = show(shared.iter());
            for i in 0..12 {
                let x = value();
                let at = (i % 3 == 2 && !plain.is_empty()).then(|| i % plain.len());
                Buffer::write(&mut ours, at, &x);
                match at {
                    Some(at) => plain[at] = x,
                    None => plain.push(x),
                }
                assert_eq!(show(ours.iter()), show(plain.iter().cloned()))
            }
            assert_eq!(show(shared.iter()), before);
            let lacks: Vec<_> = plain.iter().map(|x| matches!(x, Value::Missing)).collect();
            assert_eq!((0..ours.len()).map(|i| ours.lacks(i)).collect::<Vec<_>>(), lacks);
            if !matches!(*ours, Buffer::Mixed(_)) {
                assert_eq!(ours.complete(), !lacks.contains(&true))
            }
            let (from, to) = (plain.len() / 3, plain.len() / 2);
            assert_eq!(show(ours.part(from..to).iter()), show(plain[from..to].iter().cloned()));
            let some = (0..plain.len()).rev().step_by(2);
            let picked = some.clone().map(|i| plain[i].clone());
            assert_eq!(show(ours.pick(some).iter()), show(picked));
            let again = Buffer::from(plain.clone());
            assert_eq!(show(again.iter()), show(plain.iter().cloned()));
            assert_eq!(*ours == again, plain.iter().eq(plain.iter()));
            kinds[match again {
                Buffer::Int(_) => 0,
                Buffer::MaybeInt(_) => 1,
                Buffer::Mixed(_) => 2,
                Buffer::Bool(_) => 5,
                Buffer::Real(_) => 6,
                Buffer::MaybeReal(_) => 7,
                _ => 3,
            }] += 1
        }
        assert!([0, 1, 2, 5, 6, 7].iter().all(|i| kinds[*i] > 300), "{kinds:?}")
    }
}

/// Why something with a file did not work, in the same words on every system.
fn reason(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        NotFound => "no such file or folder",
        AlreadyExists => "already exists",
        PermissionDenied => "permission denied",
        NotADirectory => "not a folder",
        IsADirectory => "is a folder",
        InvalidFilename => "file name is too long or has a character this system does not allow",
        CrossesDevices => "on another disk, use copy_file instead",
        InvalidData => "not UTF-8 text",
        // Windows says it in other words.
        InvalidInput if e.to_string().contains("cannot contain NULs") => {
            "file name contained an unexpected NUL byte"
        }
        _ => return e.to_string(),
    }
    .into()
}
/// Writes a file next to this one and gives it the name when all of it is there, so that a
/// problem on the way leaves the old one as it was.
fn replace_file(
    path: &str,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> R<()> {
    use std::fs;
    let fail = |e: std::io::Error| format!("{path}: {}", reason(&e));
    // Through a link instead of replacing the link itself.
    let target = match fs::symlink_metadata(path) {
        Ok(_) => allow::resolve(path).map_err(fail)?,
        Err(_) => path.into(),
    };
    let old = fs::metadata(&target).ok();
    if let Some(old) = &old {
        if !old.is_file() {
            return Err(format!("{path}: is a folder"));
        }
        if old.permissions().readonly() {
            return Err(format!("{path}: permission denied"));
        }
    }
    let new = target.with_file_name(format!(".tai-new-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&new).map_err(fail)?;
    let mut done = write(&mut file);
    if done.is_ok()
        && let Some(old) = old
    {
        done = file.set_permissions(old.permissions())
    }
    let done = done
        .and_then(|()| file.sync_all())
        .map(|()| drop(file))
        .and_then(|()| fs::rename(&new, &target));
    if done.is_err() {
        _ = fs::remove_file(&new)
    }
    done.map_err(fail)
}
