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
            _ => false,
        }
    }
}
// Homogeneous vectors own just the numeric lanes. A mixed update widens
// storage once, without changing the type of any existing element.
#[derive(Clone)]
#[repr(C, u8)]
enum Buffer {
    Int(Vec<i64>),
    Real(Vec<f64>),
    Mixed(Vec<Value>),
    Categories(Vec<u16>, Rc<Vec<Str>>),
}
impl PartialEq for Buffer {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Real(a), Self::Real(b)) => a == b,
            (Self::Mixed(a), Self::Mixed(b)) => a == b,
            _ => self.len() == other.len() && self.iter().eq(other.iter()),
        }
    }
}
impl From<Vec<Value>> for Buffer {
    fn from(v: Vec<Value>) -> Self {
        if matches!(v.first(), Some(Value::Int(_))) && v.iter().all(|x| matches!(x, Value::Int(_)))
        {
            Self::Int(
                v.iter()
                    .map(|x| {
                        if let Value::Int(i) = x {
                            *i
                        } else {
                            unreachable!()
                        }
                    })
                    .collect(),
            )
        } else if matches!(v.first(), Some(Value::F64(_)))
            && v.iter().all(|x| matches!(x, Value::F64(_)))
        {
            Self::Real(
                v.iter()
                    .map(|x| {
                        if let Value::F64(i) = x {
                            *i
                        } else {
                            unreachable!()
                        }
                    })
                    .collect(),
            )
        } else {
            Self::Mixed(v)
        }
    }
}
impl Buffer {
    fn len(&self) -> usize {
        match self {
            Self::Int(v) => v.len(),
            Self::Real(v) => v.len(),
            Self::Mixed(v) => v.len(),
            Self::Categories(ids, _) => ids.len(),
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
        }
    }
    // Only compiled programs use it.
    #[allow(dead_code)]
    fn int_at(&self, i: usize) -> R<i64> {
        if let Self::Int(v) = self {
            v.get(i)
                .copied()
                .ok_or_else(|| "index out of bounds".into())
        } else {
            self.get(i).ok_or("index out of bounds")?.int()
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
            Self::Categories(_, _) => self.iter().map(|x| x.num()).sum::<R<f64>>()?,
        };
        // Rust sums nothing to -0, which would print as such.
        Ok(total + 0.)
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
            match value {
                Value::Int(x) => {
                    *items = Rc::new(Self::Int(vec![*x]));
                    return;
                }
                Value::F64(x) => {
                    *items = Rc::new(Self::Real(vec![*x]));
                    return;
                }
                _ => {}
            }
        }
        if !matches!(
            (items.as_ref(), value),
            (Self::Int(_), Value::Int(_)) | (Self::Real(_), Value::F64(_)) | (Self::Mixed(_), _)
        ) {
            let mut v = Vec::with_capacity(items.len() + usize::from(index.is_none()));
            v.extend(items.iter());
            put(&mut v, index, value.clone());
            *items = Rc::new(Self::Mixed(v));
            return;
        }
        match (Rc::make_mut(items), value) {
            (Self::Int(v), Value::Int(x)) => put(v, index, *x),
            (Self::Real(v), Value::F64(x)) => put(v, index, *x),
            (Self::Mixed(v), x) => put(v, index, x.clone()),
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
            .ok_or_else(|| format!("missing column '{key}'"))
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
        let b = match c.as_ref() {
            Buffer::Int(v) => Buffer::Int(self.indices().map(|i| v[i]).collect()),
            Buffer::Real(v) => Buffer::Real(self.indices().map(|i| v[i]).collect()),
            Buffer::Categories(keys, dict) => {
                Buffer::Categories(self.indices().map(|i| keys[i]).collect(), dict.clone())
            }
            Buffer::Mixed(v) => Buffer::Mixed(self.indices().map(|i| v[i].clone()).collect()),
        };
        Ok(Value::Array(Rc::new(b)))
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
            Self::Struct(x) => x.shape().name,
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
        }
    }
    fn check(&self, t: &str) -> R<()> {
        if t.is_empty() || t == self.ty() {
            return Ok(());
        }
        let (base, elem) = collection(t);
        if base == self.ty() && !elem.is_empty() {
            match self {
                Self::Array(items) => {
                    if matches!(
                        (items.as_ref(), elem),
                        (Buffer::Int(_), "Int") | (Buffer::Real(_), "Float64")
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
fn field(a: &Value, key: &str) -> R<Value> {
    match a {
        Value::Frame(df) => df.extract(key),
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
    /// The value of a name in a Dict or struct.
    fn part(&self, name: &str) -> Option<&Value> {
        match self {
            Self::Dict(d) => d.get(name),
            Self::Struct(s) => s.get(name),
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
        _ => return None,
    })
}
fn print(v: &[Value]) -> R<Value> {
    print_values(v).map_err(|e| e.to_string())?;
    Ok(Value::Unit)
}
fn length(v: &[Value]) -> R<Value> {
    let count = match v {
        [Value::String(s)] => s.count(),
        [Value::Array(a)] => a.len(),
        [Value::Dict(d)] => d.len(),
        [Value::Struct(s)] => s.values().len(),
        [Value::Frame(df)] => df.len(),
        [x] => return Err(format!("len cannot accept {}", x.ty())),
        _ => return Err("len expects one Array or String".into()),
    };
    Ok(Value::Int(count as i64))
}
fn has(v: &[Value]) -> R<Value> {
    match v {
        [x @ (Value::Dict(_) | Value::Struct(_)), Value::String(k)] => {
            Ok(Value::Bool(x.part(k).is_some()))
        }
        _ => Err("invalid dictionary arguments".into()),
    }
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
            Self::F64(x) => x.fmt(f),
            Self::Int(x) => x.fmt(f),
            Self::Bool(x) => x.fmt(f),
            Self::String(x) => f.write_str(x),
            Self::Scan(x) => write!(f, "CsvScan({:?}, {} steps)", x.path, x.steps.len()),
            Self::Frame(x) => x.fmt(f),
            Self::Missing => f.write_str("NA"),
            Self::Unit => f.write_str("()"),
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
