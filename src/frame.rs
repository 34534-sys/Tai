use super::*;
use Value::{Array, F64, Int, String as Text};
use std::collections::{HashMap, HashSet};
use std::io::BufRead;

pub fn is_join(n: &str) -> bool {
    matches!(n, "inner_join" | "left_join" | "semi_join" | "anti_join")
}
pub fn deferred(n: &str) -> bool {
    is_join(n)
        || matches!(
            n,
            "select" | "filter" | "mutate" | "group_by" | "drop_na" | "fill_na"
        )
}
pub fn signature(name: &str) -> Option<(&'static [&'static str], &'static str)> {
    Some(match name {
        n if is_join(n) => (&["DataFrame", "DataFrame", "String"], "DataFrame"),
        "is_na" => (&[""], "Bool"),
        "na" => (&[], "Missing"),
        "drop_na" => (&["DataFrame", "String"], "DataFrame"),
        "fill_na" => (&["DataFrame", "String", ""], "DataFrame"),
        "read_csv_as" => (&["String", "Dict"], "DataFrame"),
        "write_csv" => (&["DataFrame", "String"], "Unit"),
        "mutate" => (
            &["DataFrame", "String", "String", "String", ""],
            "DataFrame",
        ),
        "scan_csv" => (&["String"], "CsvScan"),
        "scan_csv_as" => (&["String", "Dict"], "CsvScan"),
        "read_csv" => (&["String"], "DataFrame"),
        "dataframe" => (&["Dict"], "DataFrame"),
        "nrow" | "ncol" => (&["DataFrame"], "Int"),
        "names" => (&["DataFrame"], "Array<String>"),
        "select" | "summarize" => (&["DataFrame", "Array"], "DataFrame"),
        "group_by" | "arrange" => (&["DataFrame", "String"], "DataFrame"),
        "head" => (&["DataFrame", "Int"], "DataFrame"),
        "filter" => (&["DataFrame", "String", "String", ""], "DataFrame"),
        _ => return None,
    })
}
fn frame(cols: Vec<(String, Rc<Buffer>)>) -> R<Value> {
    let mut keys = HashSet::new();
    let Some((_, first)) = cols.first() else {
        return Err("expected at least one column".into());
    };
    for (key, col) in &cols {
        if key.is_empty() || !keys.insert(key) {
            return Err(format!("empty or duplicate column '{key}'"));
        }
        if col.len() != first.len() {
            return Err(format!("length mismatch in '{key}'"));
        }
    }
    Ok(Value::Frame(Rc::new(Frame {
        columns: cols,
        rows: None,
        group: vec![],
    })))
}
fn text(v: &Value) -> R<&str> {
    if let Text(s) = v {
        Ok(s)
    } else {
        Err("expected column name".into())
    }
}
const BATCH: usize = 4096;
enum Builder {
    Categories(Vec<u16>, Vec<Rc<String>>, HashMap<String, u16>),
    Nullable(String, Vec<Value>),
    Skip,
    FixedInts(Vec<i64>),
    Empty,
    Ints(Vec<i64>),
    Reals(Vec<f64>),
    Strings(Vec<Value>, HashMap<String, Rc<String>>),
}
// Short unsigned fields are common. Preserve signs, whitespace, full i64
// boundaries and the existing float promotion rules via the standard parser.
fn csv_int(s: &str) -> Result<i64, std::num::ParseIntError> {
    if !s.is_empty() && s.len() <= 18 {
        let mut n = 0;
        for b in s.bytes() {
            let digit = b.wrapping_sub(b'0');
            if digit > 9 {
                return s.trim().parse();
            }
            n = n * 10 + i64::from(digit);
        }
        return Ok(n);
    }
    s.trim().parse()
}
impl Builder {
    fn push(&mut self, s: &str) -> R<()> {
        let numeric = || s.trim().parse::<f64>().ok().filter(|x| x.is_finite());
        match self {
            Self::Nullable(ty, v) => {
                v.push(if s.is_empty() || s == "NA" {
                    Value::Missing
                } else {
                    match ty.as_str() {
                        "Int?" => Int(s.trim().parse().map_err(|_| "expected Int or NA")?),
                        "Float64?" => F64(numeric().ok_or("expected finite number or NA")?),
                        _ => Text(Rc::new(s.to_owned())),
                    }
                });
            }
            Self::Skip => {}
            Self::FixedInts(v) => v.push(
                csv_int(s)
                    .map_err(|_| "expected Int, use scan_csv_as with Float64 for decimals")?,
            ),
            Self::Empty => {
                let t = s.trim();
                if t.len() > 1 && t.starts_with('0') && t.bytes().all(|b| b.is_ascii_digit()) {
                    *self = Self::Categories(vec![], vec![], HashMap::new());
                } else if let Ok(i) = t.parse::<i64>() {
                    *self = Self::Ints(vec![i]);
                    return Ok(());
                } else if let Some(f) = numeric() {
                    *self = Self::Reals(vec![f]);
                    return Ok(());
                } else {
                    *self = Self::Categories(vec![], vec![], HashMap::new())
                }
                self.push(s)?
            }
            Self::Ints(v) => {
                if let Ok(i) = csv_int(s) {
                    v.push(i)
                } else {
                    let f = numeric().ok_or("expected finite number")?;
                    let mut out: Vec<f64> = v.iter().map(|&x| x as f64).collect();
                    out.push(f);
                    *self = Self::Reals(out);
                }
            }
            Self::Reals(v) => v.push(numeric().ok_or("expected finite number")?),
            Self::Categories(ids, dict, cache) => {
                if let Some(&id) = cache.get(s) {
                    ids.push(id)
                } else if dict.len() < 4096 && s.len() <= 128 {
                    let id = dict.len() as u16;
                    cache.insert(s.to_owned(), id);
                    dict.push(Rc::new(s.to_owned()));
                    ids.push(id)
                } else {
                    // A long or high-cardinality column returns to plain values.
                    let mut values = Vec::with_capacity(ids.len() + 1);
                    values.extend(ids.iter().map(|&id| Text(dict[id as usize].clone())));
                    let saved = std::mem::take(cache)
                        .into_iter()
                        .map(|(k, id)| (k, dict[id as usize].clone()))
                        .collect();
                    *self = Self::Strings(values, saved);
                    self.push(s)?
                }
            }
            Self::Strings(v, cache) => {
                let item = if let Some(x) = cache.get(s) {
                    x.clone()
                } else {
                    let x = Rc::new(s.to_owned());
                    if cache.len() < 4096 && s.len() <= 128 {
                        cache.insert(s.into(), x.clone());
                    }
                    x
                };
                v.push(Text(item));
            }
        }
        Ok(())
    }
    fn finish(self) -> Rc<Buffer> {
        Rc::new(match self {
            Self::Empty => Buffer::Mixed(vec![]),
            Self::Nullable(_, v) => Buffer::Mixed(v),
            Self::Skip => unreachable!(),
            Self::Ints(v) | Self::FixedInts(v) => Buffer::Int(v),
            Self::Reals(v) => Buffer::Real(v),
            Self::Strings(v, _) => Buffer::Mixed(v),
            Self::Categories(ids, dict, _) => Buffer::Categories(ids, Rc::new(dict)),
        })
    }
}
// Most records borrow fields from a reusable line. Delegate quoted records
// (including embedded newlines and escaped quotes) to Tai's strict CSV reader.
fn take_batch(cols: &mut [(String, Builder)]) -> R<Value> {
    let mut output = Vec::new();
    for (name, col) in cols {
        let next = match col {
            Builder::Nullable(t, _) => Builder::Nullable(t.clone(), vec![]),
            Builder::Skip => continue,
            Builder::Empty => Builder::Empty,
            Builder::Ints(_) | Builder::FixedInts(_) => Builder::FixedInts(Vec::new()),
            Builder::Reals(_) => Builder::Reals(Vec::new()),
            Builder::Strings(_, _) | Builder::Categories(..) => {
                Builder::Categories(vec![], vec![], HashMap::new())
            }
        };
        output.push((name.clone(), std::mem::replace(col, next).finish()));
    }
    frame(output)
}
fn configure(cols: &mut [(String, Builder)], plan: &Scan) -> R<()> {
    for (name, ty) in plan.schema.iter() {
        let Some((_, col)) = cols.iter_mut().find(|c| c.0 == name.as_ref()) else {
            return Err(format!("missing column '{name}'"));
        };
        *col = match text(ty)? {
            t @ ("Int?" | "Float64?" | "String?") => Builder::Nullable(t.into(), vec![]),
            "Int" => Builder::FixedInts(vec![]),
            "Float64" => Builder::Reals(vec![]),
            "String" => Builder::Categories(vec![], vec![], HashMap::new()),
            _ => {
                return Err(format!(
                    "unknown CSV type for '{name}', expected Int, Float64 or String"
                ));
            }
        }
    }
    // A leading select projects unused fields before decoding their values.
    if let Some((name, params)) = plan.steps.first()
        && name == "select"
        && let [Array(keys)] = params.as_slice()
    {
        let mut keep = HashSet::new();
        for key in keys.iter() {
            let k = text(&key)?;
            if !cols.iter().any(|c| c.0 == k) {
                return Err(format!("missing column '{k}'"));
            }
            keep.insert(k.to_owned());
        }
        for (k, col) in cols {
            if !keep.contains(k) {
                *col = Builder::Skip;
            }
        }
    }
    Ok(())
}
fn read(path: &str, schema: Option<&Fields>) -> R<Value> {
    let mut result = None;
    batches(path, None, schema, |v| {
        result = Some(v);
        Ok(())
    })?;
    result.ok_or("expected a CSV header".into())
}
fn batches(
    path: &str,
    plan: Option<&Scan>,
    schema: Option<&Fields>,
    mut consume: impl FnMut(Value) -> R<()>,
) -> R<()> {
    let file = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let mut reader = std::io::BufReader::with_capacity(65536, file);
    let mut line = String::new();
    let mut rec = 0usize;
    let mut cols: Vec<(String, Builder)> = vec![];
    loop {
        // Borrow a complete, unquoted prefix. Leave partial records,
        // quotes and invalid UTF-8 to the line reader for identical errors.
        if rec > 0 {
            let bytes = reader.fill_buf().map_err(|e| e.to_string())?;
            let prefix = bytes.iter().position(|&b| b == b'"').unwrap_or(bytes.len());
            let end = bytes[..prefix]
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(0, |i| i + 1);
            if end > 0
                && let Ok(block) = std::str::from_utf8(&bytes[..end])
            {
                for row in block.lines() {
                    rec += 1;
                    if row.contains('\r') {
                        return Err(format!("unexpected CR at record {rec}"));
                    }
                    let mut fields = row.split(',');
                    for (name, col) in &mut cols {
                        let item = fields
                            .next()
                            .ok_or_else(|| format!("missing field at record {rec}"))?;
                        col.push(item)
                            .map_err(|e| format!("CSV record {rec}, column '{name}': {e}"))?;
                    }
                    if fields.next().is_some() {
                        return Err(format!("extra field at record {rec}"));
                    }
                    if plan.is_some() && (rec - 1).is_multiple_of(BATCH) {
                        consume(take_batch(&mut cols)?)?
                    }
                }
                reader.consume(end);
                continue;
            }
        }
        line.clear();
        if reader.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            break;
        }
        rec += 1;
        if rec == 1 && line.starts_with('\u{feff}') {
            line.drain(..3);
        }
        let mut count = 0;
        let mut field = |s: &str| -> R<()> {
            if rec == 1 {
                if s.is_empty() || cols.iter().any(|(k, _)| k == s) {
                    return Err(format!("empty or duplicate header '{s}'"));
                }
                cols.push((s.to_owned(), Builder::Empty));
            } else {
                let (name, col) = cols
                    .get_mut(count)
                    .ok_or_else(|| format!("extra field at record {rec}"))?;
                col.push(s)
                    .map_err(|e| format!("CSV record {rec}, column '{name}': {e}"))?;
            }
            count += 1;
            Ok(())
        };
        if line.contains('"') {
            let mut quotes = line.matches('"').count();
            while !quotes.is_multiple_of(2) {
                let start = line.len();
                if reader.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                    return Err(format!("unclosed quote at record {rec}"));
                }
                quotes += line[start..].matches('"').count();
            }
            let mut parsed = data::records(line.as_bytes())?;
            let Some(Array(row)) = parsed
                .next()
                .transpose()
                .map_err(|e| format!("record {rec}: {e}"))?
            else {
                return Err("invalid CSV row".into());
            };
            if parsed.next().is_some() {
                return Err(format!("unexpected CR at record {rec}"));
            }
            for item in row.iter() {
                field(text(&item)?)?
            }
        } else {
            let row = line.strip_suffix('\n').unwrap_or(&line);
            let row = row.strip_suffix('\r').unwrap_or(row);
            if row.contains('\r') {
                return Err(format!("unexpected CR at record {rec}"));
            }
            for item in row.split(',') {
                field(item)?
            }
        }
        if count != cols.len() {
            return Err(format!("missing field at record {rec}"));
        }
        if rec == 1
            && let Some(types) = schema
        {
            configure(
                &mut cols,
                &Scan {
                    path: Rc::new(path.into()),
                    schema: types.clone(),
                    steps: vec![],
                },
            )?;
        }
        if let Some(plan) = plan {
            if rec == 1 {
                configure(&mut cols, plan)?;
            } else if (rec - 1).is_multiple_of(BATCH) {
                consume(take_batch(&mut cols)?)?
            }
        }
    }
    if rec == 0 {
        return Err("expected a CSV header".into());
    }
    if plan.is_none() || rec == 1 || !(rec - 1).is_multiple_of(BATCH) {
        consume(take_batch(&mut cols)?)?
    }
    Ok(())
}
fn compare(a: &Value, b: &Value) -> R<std::cmp::Ordering> {
    match (a, b) {
        (Int(x), Int(y)) => Ok(x.cmp(y)),
        (Text(x), Text(y)) => Ok(x.cmp(y)),
        (Value::Bool(x), Value::Bool(y)) => Ok(x.cmp(y)),
        _ => a
            .num()?
            .partial_cmp(&b.num()?)
            .ok_or("unordered value".into()),
    }
}
// Only flat slices cross worker boundaries. On arithmetic failure replay the
// scalar path so the first error and its source index stay identical.
fn column<T: Copy + Default + Send>(
    n: usize,
    workers: usize,
    eval: impl Fn(usize) -> Option<T> + Sync,
) -> Option<Vec<T>> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let failed = AtomicBool::new(false);
    let mut out = vec![T::default(); n];
    parallel::chunks(
        &mut out,
        65536,
        if n < 131072 {
            1
        } else {
            parallel::limit(workers)
        },
        |base, part| {
            for (j, dest) in part.iter_mut().enumerate() {
                let Some(v) = eval(base + j) else {
                    failed.store(true, Ordering::Relaxed);
                    break;
                };
                *dest = v;
            }
        },
    );
    (!failed.load(Ordering::Relaxed)).then_some(out)
}

fn dense(
    left: &Buffer,
    right: Option<&Buffer>,
    rhs: &Value,
    op: &str,
    workers: usize,
) -> Option<Buffer> {
    let n = left.len();
    if let Buffer::Int(x) = left {
        let operand = match (right, rhs) {
            (Some(Buffer::Int(y)), _) => Some((Some(y.as_slice()), 0)),
            (None, Int(k)) => Some((None, *k)),
            _ => None,
        };
        if let Some((y, k)) = operand {
            let b = |i: usize| y.map_or(k, |v| v[i]);
            return match op {
                "+" => column(n, workers, |i| x[i].checked_add(b(i))),
                "-" => column(n, workers, |i| x[i].checked_sub(b(i))),
                "*" => column(n, workers, |i| x[i].checked_mul(b(i))),
                "/" => column(n, workers, |i| x[i].checked_div(b(i))),
                "%" => column(n, workers, |i| x[i].checked_rem(b(i))),
                _ => None,
            }
            .map(Buffer::Int);
        }
    }
    // F32 scalar operations on integers require rounding in math::binary.
    if right.is_none() && matches!(rhs, Value::F32(_)) {
        return None;
    }
    fn numbers(c: &Buffer) -> Option<impl Fn(usize) -> f64 + Sync + '_> {
        let (ints, reals) = match c {
            Buffer::Int(x) => (Some(x.as_slice()), &[][..]),
            Buffer::Real(x) => (None, x.as_slice()),
            _ => return None,
        };
        Some(move |i: usize| ints.map_or_else(|| reals[i], |x| x[i] as f64))
    }
    let a = numbers(left)?;
    let (col, k) = match right {
        Some(c) => (Some(numbers(c)?), 0.),
        None => (None, rhs.num().ok()?),
    };
    let b = |i| col.as_ref().map_or(k, |f| f(i));
    match op {
        "+" => column(n, workers, |i| Some(a(i) + b(i))),
        "-" => column(n, workers, |i| Some(a(i) - b(i))),
        "*" => column(n, workers, |i| Some(a(i) * b(i))),
        "/" => column(n, workers, |i| {
            let y = b(i);
            (y != 0.).then(|| a(i) / y)
        }),
        "%" => column(n, workers, |i| {
            let y = b(i);
            (y != 0.).then(|| a(i) % y)
        }),
        _ => None,
    }
    .map(Buffer::Real)
}

// One bit per row. Decode in input order and allocate the index vector once.
fn selected(
    values: &[i64],
    base_index: usize,
    workers: usize,
    keep: impl Fn(i64) -> bool + Sync,
) -> RowMap {
    let mut masks = vec![0u64; values.len().div_ceil(64)];
    parallel::chunks(&mut masks, 1024, parallel::limit(workers), |base, part| {
        for (word, rows) in part.iter_mut().zip(values[base * 64..].chunks(64)) {
            let mut mask = 0;
            for (bit, &x) in rows.iter().enumerate() {
                mask |= (keep(x) as u64) << bit;
            }
            *word = mask;
        }
    });
    let count: usize = masks.iter().map(|m| m.count_ones() as usize).sum();
    if count == 0 {
        return RowMap::Span(0..0);
    }
    let first = masks
        .iter()
        .enumerate()
        .find(|(_, m)| **m != 0)
        .map(|(i, m)| i * 64 + m.trailing_zeros() as usize)
        .unwrap();
    let end = masks
        .iter()
        .enumerate()
        .rev()
        .find(|(_, m)| **m != 0)
        .map(|(i, m)| (i + 1) * 64 - m.leading_zeros() as usize)
        .unwrap();
    if end - first == count {
        return RowMap::Span(base_index + first..base_index + end);
    }
    let mut rows = Vec::with_capacity(count);
    for (block, mut bits) in masks.into_iter().enumerate() {
        while bits != 0 {
            rows.push(base_index + block * 64 + bits.trailing_zeros() as usize);
            bits &= bits - 1;
        }
    }
    RowMap::Ids(rows)
}

fn filter(df: &Frame, key: &str, op: &str, rhs: &Value, workers: usize) -> R<RowMap> {
    let c = df.col(key)?;
    let span = match df.rows.as_deref() {
        None => Some(0..df.len()),
        Some(RowMap::Span(r)) => Some(r.clone()),
        _ => None,
    };
    if let Some(range) = span
        && df.len() >= 4096
        && let (Buffer::Int(v), Int(k)) = (c.as_ref(), rhs)
    {
        let start = range.start;
        let v = &v[range];
        return Ok(match op {
            ">" => selected(v, start, workers, |x| x > *k),
            ">=" => selected(v, start, workers, |x| x >= *k),
            "<" => selected(v, start, workers, |x| x < *k),
            "<=" => selected(v, start, workers, |x| x <= *k),
            "==" => selected(v, start, workers, |x| x == *k),
            "!=" => selected(v, start, workers, |x| x != *k),
            _ => return Err("invalid comparison".into()),
        });
    }
    let mut rows = Vec::new();
    for i in df.indices() {
        let order = match (c.as_ref(), rhs) {
            (Buffer::Int(v), Int(x)) => v[i].cmp(x),
            _ => compare(&c.get(i).unwrap(), rhs)?,
        };
        if match op {
            ">" => order.is_gt(),
            ">=" => order.is_ge(),
            "<" => order.is_lt(),
            "<=" => order.is_le(),
            "==" => order.is_eq(),
            "!=" => order.is_ne(),
            _ => return Err("invalid comparison".into()),
        } {
            rows.push(i)
        }
    }
    Ok(RowMap::Ids(rows))
}
#[derive(Hash, PartialEq, Eq)]
enum Key {
    Int(i64),
    Text(Rc<String>),
    Bool(bool),
    Float(u64),
}
fn key(c: &Buffer, i: usize) -> R<Key> {
    match c {
        Buffer::Int(v) => Ok(Key::Int(v[i])),
        Buffer::Categories(ids, dict) => Ok(Key::Text(dict[ids[i] as usize].clone())),
        Buffer::Real(v) if v[i].is_finite() => {
            Ok(Key::Float(if v[i] == 0. { 0 } else { v[i].to_bits() }))
        }
        Buffer::Mixed(v) => match &v[i] {
            Text(s) => Ok(Key::Text(s.clone())),
            Int(x) => Ok(Key::Int(*x)),
            F64(x) if x.is_finite() => Ok(Key::Float(if *x == 0. { 0 } else { x.to_bits() })),
            Value::Missing => Err("missing group key, use fill_na or drop_na".into()),
            Value::Bool(x) => Ok(Key::Bool(*x)),
            _ => Err("expected a homogeneous grouping column".into()),
        },
        _ => Err("non-finite group key".into()),
    }
}
#[derive(Clone, Copy)]
enum Op {
    Count,
    Sum,
    Mean,
    Min,
    Max,
}
#[derive(Clone, Default)]
struct Acc {
    count: i64,
    int: i128,
    real: f64,
    correction: f64,
    floating: bool,
}
impl Acc {
    fn add(&mut self, op: Op, c: Option<&Buffer>, i: usize) -> R<()> {
        self.count += 1;
        let Some(c) = c else { return Ok(()) };
        let integer = match c {
            Buffer::Int(v) => Some(v[i]),
            Buffer::Mixed(v) => match v[i] {
                Int(x) => Some(x),
                Value::Missing => {
                    return Err("missing aggregate input, use fill_na or drop_na".into());
                }
                _ => None,
            },
            _ => None,
        };
        if let Some(x) = integer
            && !self.floating
        {
            let x = x as i128;
            self.int = match op {
                Op::Min | Op::Max if self.count == 1 => x,
                Op::Min => self.int.min(x),
                Op::Max => self.int.max(x),
                _ => self.int + x,
            };
        } else {
            if !self.floating {
                self.floating = true;
                self.real = self.int as f64;
            }
            let x = match c {
                Buffer::Real(v) => v[i],
                _ => c.get(i).unwrap().num()?,
            };
            if !x.is_finite() {
                return Err("non-finite aggregate input".into());
            }
            match op {
                Op::Min | Op::Max if self.count == 1 => self.real = x,
                Op::Min => self.real = self.real.min(x),
                Op::Max => self.real = self.real.max(x),
                _ => {
                    let next = self.real + x;
                    self.correction += if self.real.abs() >= x.abs() {
                        (self.real - next) + x
                    } else {
                        (x - next) + self.real
                    };
                    self.real = next;
                }
            }
        }
        Ok(())
    }
    fn finish(&self, op: Op, integer: bool) -> R<Value> {
        if matches!(op, Op::Count) {
            return Ok(Int(self.count));
        }
        if self.count == 0 && !matches!(op, Op::Sum) {
            return Err("empty aggregation".into());
        }

        let integer = if self.count == 0 {
            integer
        } else {
            !self.floating
        };
        if integer && !matches!(op, Op::Mean) {
            return Ok(Int(self.int.try_into().map_err(|_| "integer overflow")?));
        }
        let mut result = if integer {
            self.int as f64
        } else {
            self.real + self.correction
        };
        if matches!(op, Op::Mean) {
            result /= self.count as f64
        }
        if !result.is_finite() {
            return Err("non-finite aggregate".into());
        }
        Ok(F64(result))
    }
}
#[derive(Default)]
struct Reduction {
    lookup: HashMap<Key, usize>,
    labels: Vec<Vec<Value>>,
    combinations: HashMap<Vec<Key>, usize>,
    states: Vec<Vec<Acc>>,
    output: Vec<(String, Op, bool)>,
    group: Vec<String>,
}
// Each worker emits groups in encounter order. Merge partials in partition
// order, never hash iteration order. No Rc or dynamic values cross threads.
type IntOp<'a> = (Op, Option<&'a [i64]>);
type PartialGroups = Vec<(usize, Vec<Acc>)>;
fn partition_groups<K: Copy + Eq + std::hash::Hash + Sync>(
    keys: &[K],
    rows: Option<&RowMap>,
    offset: usize,
    ops: &[IntOp<'_>],
    workers: usize,
) -> Option<Vec<PartialGroups>> {
    let jobs = workers.min(keys.len().div_ceil(16384));
    let width = keys.len().div_ceil(jobs);
    let mut parts: Vec<Option<PartialGroups>> = (0..jobs).map(|_| None).collect();
    parallel::chunks(&mut parts, 1, jobs, |job, dst| {
        let start = job * width;
        let mut lookup = HashMap::<K, usize>::new();
        let mut groups = PartialGroups::new();
        for (j, &k) in keys[start..keys.len().min(start + width)]
            .iter()
            .enumerate()
        {
            let pos = offset + start + j;
            let i = rows.map_or(pos, |r| r.at(pos));
            let id = *lookup.entry(k).or_insert_with(|| {
                groups.push((i, vec![Acc::default(); ops.len()]));
                groups.len() - 1
            });
            if groups.len() * ops.len() > 4096 {
                return;
            }
            for (a, (op, col)) in groups[id].1.iter_mut().zip(ops) {
                a.count += 1;
                if let Some(v) = col {
                    let x = i128::from(v[i]);
                    a.int = match op {
                        Op::Max | Op::Min if a.count == 1 => x,
                        Op::Max => a.int.max(x),
                        Op::Min => a.int.min(x),
                        _ => a.int + x,
                    };
                }
            }
        }
        dst[0] = Some(groups)
    });
    parts.into_iter().collect()
}
fn grouped_int(df: &Frame, c: &Buffer, ops: &[IntOp<'_>], workers: usize) -> Option<PartialGroups> {
    let rows = df.rows.as_deref();
    let mut lookup = HashMap::<Key, usize>::new();
    let mut result = PartialGroups::new();
    // Bound temporary key storage, even for a very large filtered view.
    for offset in (0..df.len()).step_by(131072) {
        let end = (offset + 131072).min(df.len());
        let parts = match c {
            Buffer::Categories(ids, _) => {
                if let Some(rows) = rows {
                    let keys: Vec<_> = (offset..end).map(|i| ids[rows.at(i)]).collect();
                    partition_groups(&keys, Some(rows), offset, ops, workers)?
                } else {
                    partition_groups(&ids[offset..end], None, offset, ops, workers)?
                }
            }
            Buffer::Int(v) if rows.is_none() => {
                partition_groups(&v[offset..end], rows, offset, ops, workers)?
            }
            Buffer::Int(v) => {
                let keys: Vec<_> = (offset..end).map(|i| v[rows.unwrap().at(i)]).collect();
                partition_groups(&keys, rows, offset, ops, workers)?
            }
            Buffer::Mixed(v) => {
                let keys = (offset..end)
                    .map(|p| {
                        let i = rows.map_or(p, |r| r.at(p));
                        if let Text(s) = &v[i] {
                            Some(s.as_str())
                        } else {
                            None
                        }
                    })
                    .collect::<Option<Vec<_>>>()?;
                partition_groups(&keys, rows, offset, ops, workers)?
            }
            _ => return None,
        };
        for (i, partial) in parts.into_iter().flatten() {
            let k = key(c, i).ok()?;
            if let Some(&idx) = lookup.get(&k) {
                for ((a, b), (op, _)) in result[idx].1.iter_mut().zip(partial).zip(ops) {
                    a.count += b.count;
                    a.int = match op {
                        Op::Min => a.int.min(b.int),
                        Op::Max => a.int.max(b.int),
                        _ => a.int + b.int,
                    }
                }
            } else {
                lookup.insert(k, result.len());
                result.push((i, partial));
                if result.len() * ops.len() > 8192 {
                    return None;
                }
            }
        }
    }
    Some(result)
}

impl Reduction {
    fn append(&mut self, df: &Frame, specs: &Buffer, workers: usize) -> R<()> {
        let mut ops = vec![];
        for spec in specs.iter() {
            let Array(parts) = spec else {
                return Err("expected aggregation".into());
            };
            let parts = parts.iter().collect::<Vec<_>>();
            let [alias, fun, name] = parts.as_slice() else {
                return Err("expected aggregation triple".into());
            };
            let op = match text(fun)? {
                "count" => Op::Count,
                "sum" => Op::Sum,
                "mean" => Op::Mean,
                "min" => Op::Min,
                "max" => Op::Max,
                _ => return Err("unknown aggregation".into()),
            };
            let c = if matches!(op, Op::Count) {
                None
            } else {
                Some(df.col(text(name)?)?.as_ref())
            };
            ops.push((text(alias)?.to_string(), op, c));
        }
        if ops.is_empty() {
            return Err("expected aggregation".into());
        }
        let group = df.group.iter().map(|n| df.col(n)).collect::<R<Vec<_>>>()?;
        if self.output.is_empty() {
            self.group = df.group.clone();
            self.labels = vec![vec![]; group.len()];
            self.output = ops
                .iter()
                .map(|(alias, op, c)| (alias.clone(), *op, matches!(c, Some(Buffer::Int(_)))))
                .collect();
            if group.is_empty() {
                self.states.push(vec![Acc::default(); ops.len()]);
            }
        }
        // Only whole frames use this path. Streaming batches keep the
        // incremental reduction, including compensated floating-point sums.
        if let [col] = group.as_slice()
            && df.len() >= 65536
            && parallel::limit(workers) > 1
            && let Some(columns) = ops
                .iter()
                .map(|(_, op, c)| match c {
                    None => Some((*op, None)),
                    Some(Buffer::Int(v)) => Some((*op, Some(v.as_slice()))),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
            && let Some(groups) = grouped_int(df, col, &columns, parallel::limit(workers))
        {
            for (i, state) in groups {
                self.labels[0].push(col.get(i).unwrap());
                self.states.push(state)
            }
            return Ok(());
        }
        let Self {
            lookup,
            combinations,
            states,
            labels,
            ..
        } = self;
        let mut scratch = Vec::with_capacity(group.len());
        for i in df.indices() {
            let mut insert = || {
                for (values, col) in labels.iter_mut().zip(&group) {
                    values.push(col.get(i).unwrap())
                }
                states.push(vec![Acc::default(); ops.len()]);
                states.len() - 1
            };
            let j = match group.as_slice() {
                [] => 0,
                [col] => *lookup.entry(key(col, i)?).or_insert_with(insert),
                _ => {
                    scratch.clear();
                    for col in &group {
                        scratch.push(key(col, i)?);
                    }
                    if let Some(&j) = combinations.get(&scratch) {
                        j
                    } else {
                        let j = insert();
                        combinations.insert(
                            std::mem::replace(&mut scratch, Vec::with_capacity(group.len())),
                            j,
                        );
                        j
                    }
                }
            };
            for (state, (_, op, col)) in states[j].iter_mut().zip(&ops) {
                state.add(*op, *col, i)?
            }
        }
        Ok(())
    }
    fn finish(self) -> R<Value> {
        let mut out = vec![];
        for (n, labels) in self.group.into_iter().zip(self.labels) {
            out.push((n, Rc::new(labels.into())))
        }
        for (j, (alias, op, integer)) in self.output.into_iter().enumerate() {
            let v = self
                .states
                .iter()
                .map(|s| s[j].finish(op, integer))
                .collect::<R<Vec<_>>>()?;
            out.push((alias, Rc::new(v.into())));
        }
        frame(out)
    }
}
fn summarize(df: &Frame, specs: &Buffer, workers: usize) -> R<Value> {
    let mut reduction = Reduction::default();
    reduction.append(df, specs, workers)?;
    reduction.finish()
}
fn execute(plan: &Scan, specs: &Buffer, workers: usize) -> R<Value> {
    let mut reduction = Reduction::default();
    // Prepare each right-hand index once for the entire scan.
    let indexes = plan
        .steps
        .iter()
        .map(|(op, args)| {
            if is_join(op) {
                JoinIndex::new(args).map(Some)
            } else {
                Ok(None)
            }
        })
        .collect::<R<Vec<_>>>()?;
    batches(&plan.path, Some(plan), None, |mut batch| {
        for ((op, args), index) in plan.steps.iter().zip(&indexes) {
            if let Some(index) = index {
                let Value::Frame(df) = batch else {
                    return Err("join expects DataFrame".into());
                };
                batch = index.apply(op, &df)?;
                continue;
            }
            let mut inputs = Vec::with_capacity(1 + args.len());
            inputs.push(batch);
            inputs.extend_from_slice(args);
            batch = call(op, &inputs, workers)?;
        }
        let Value::Frame(df) = batch else {
            return Err("expected DataFrame".into());
        };
        reduction.append(&df, specs, 1)
    })?;
    reduction.finish()
}
pub fn call(name: &str, args: &[Value], workers: usize) -> R<Value> {
    use Value::Frame as Table;
    let invalid = || format!("invalid arguments to {name}");
    match (name, args) {
        ("scan_csv", [Text(path)]) => {
            return Ok(Value::Scan(Rc::new(Scan {
                path: path.clone(),
                schema: Fields::new(),
                steps: vec![],
            })));
        }
        ("scan_csv_as", [Text(path), Value::Object(schema)]) if schema.0.as_ref() == "Dict" => {
            return Ok(Value::Scan(Rc::new(Scan {
                path: path.clone(),
                schema: schema.1.clone(),
                steps: vec![],
            })));
        }
        ("summarize", [Value::Scan(plan), Array(specs)]) => return execute(plan, specs, workers),
        (_, [Value::Scan(plan), params @ ..]) if deferred(name) => {
            let mut next = plan.as_ref().clone();
            next.steps.push((name.to_owned(), params.to_vec()));
            return Ok(Value::Scan(Rc::new(next)));
        }
        ("na", []) => return Ok(Value::Missing),
        ("is_na", [value]) => return Ok(Value::Bool(matches!(value, Value::Missing))),
        (_, [Table(df), params @ ..]) if is_join(name) => {
            return JoinIndex::new(params)?.apply(name, df);
        }
        ("read_csv_as", [Text(path), Value::Object(schema)]) if schema.0.as_ref() == "Dict" => {
            return read(path, Some(&schema.1));
        }
        ("read_csv", [Text(path)]) => return read(path, None),
        ("dataframe", [Value::Object(d)]) if d.0.as_ref() == "Dict" => {
            return frame(
                d.1.iter()
                    .map(|(k, v)| {
                        let Array(a) = v else {
                            return Err(format!("expected array for '{k}'"));
                        };
                        Ok((k.to_string(), a.clone()))
                    })
                    .collect::<R<_>>()?,
            );
        }
        ("write_csv", [Table(df), Text(path)]) => return export(df, path),
        ("mutate", [Table(df), Text(alias), Text(col), Text(op), rhs]) => {
            return mutate(df, alias, col, op, rhs, workers);
        }
        ("nrow", [Table(df)]) => return Ok(Int(df.len() as i64)),
        ("ncol", [Table(df)]) => return Ok(Int(df.columns.len() as i64)),
        ("names", [Table(df)]) => {
            return Ok(Array(Rc::new(Buffer::Mixed(
                df.columns
                    .iter()
                    .map(|(n, _)| Text(Rc::new(n.clone())))
                    .collect(),
            ))));
        }
        ("summarize", [Table(df), Array(specs)]) => return summarize(df, specs, workers),
        _ => (),
    }
    let Some(Table(df)) = args.first() else {
        return Err(invalid());
    };
    let mut result = df.as_ref().clone();
    match (name, &args[1..]) {
        ("drop_na", [Text(k)]) => {
            let col = df.col(k)?;
            if let Buffer::Mixed(values) = col.as_ref() {
                result.rows = Some(Rc::new(RowMap::Ids(
                    df.indices()
                        .filter(|&i| !matches!(values[i], Value::Missing))
                        .collect(),
                )));
            }
        }
        ("fill_na", [Text(k), replacement]) => {
            let col = df.col(k)?;
            if let Buffer::Mixed(values) = col.as_ref()
                && values.iter().any(|v| matches!(v, Value::Missing))
            {
                let filled = values
                    .iter()
                    .map(|v| {
                        if matches!(v, Value::Missing) {
                            replacement.clone()
                        } else {
                            v.clone()
                        }
                    })
                    .collect::<Vec<_>>();
                result.columns.iter_mut().find(|c| c.0 == **k).unwrap().1 =
                    Rc::new(Buffer::Mixed(filled));
            }
        }
        ("select", [Array(keys)]) => {
            let mut seen = HashSet::new();
            let mut cols = vec![];
            for v in keys.iter() {
                let n = text(&v)?;
                if !seen.insert(n.to_string()) {
                    return Err(format!("duplicate column '{n}'"));
                }
                cols.push((n.to_string(), df.col(n)?.clone()));
            }
            if cols.is_empty() {
                return Err("select needs columns".into());
            }
            if df.group.iter().any(|key| !seen.contains(key)) {
                return Err("select must keep the group key".into());
            }
            result.columns = cols;
        }
        ("head", [Int(n)]) if *n >= 0 => {
            let n = *n as usize;
            if n < df.len() {
                result.rows = Some(Rc::new(match df.rows.as_deref() {
                    None => RowMap::Span(0..n),
                    Some(RowMap::Span(r)) => RowMap::Span(r.start..r.start + n),
                    Some(RowMap::Ids(ids)) => RowMap::Ids(ids[..n].to_vec()),
                }));
            }
        }
        ("filter", [Text(k), Text(op), rhs]) => {
            let selected = filter(df, k, op, rhs, workers)?;
            if selected.len() != df.len() {
                result.rows = Some(Rc::new(selected));
            }
        }
        ("group_by", [Text(k)]) => {
            df.col(k)?;
            result.group = vec![k.to_string()];
        }
        ("group_by", [Array(keys)]) => {
            if keys.len() == 0 {
                return Err("group_by needs columns".into());
            }
            result.group.clear();
            let mut seen = HashSet::new();
            for item in keys.iter() {
                let name = text(&item)?;
                df.col(name)?;
                if !seen.insert(name.to_string()) {
                    return Err(format!("duplicate group column '{name}'"));
                }
                result.group.push(name.to_string());
            }
        }
        ("arrange", [Text(k)]) => {
            let col = df.col(k)?;
            let mut ids = df.indices().collect::<Vec<_>>();
            match col.as_ref() {
                Buffer::Categories(keys, dict) => {
                    ids.sort_by(|&i, &j| dict[keys[i] as usize].cmp(&dict[keys[j] as usize]))
                }
                Buffer::Int(v) => ids.sort_by_key(|&i| v[i]),
                Buffer::Real(v) => ids.sort_by(|&i, &j| v[i].total_cmp(&v[j])),
                Buffer::Mixed(v) => {
                    if let Some(&first) = ids.first() {
                        for &i in &ids {
                            compare(&v[first], &v[i])?;
                        }
                    }
                    ids.sort_by(|&i, &j| compare(&v[i], &v[j]).unwrap());
                }
            }
            result.rows = Some(Rc::new(RowMap::Ids(ids)))
        }
        _ => return Err(invalid()),
    }
    Ok(Table(Rc::new(result)))
}

// Keep computed data aligned with the source columns. Excluded rows are never
// evaluated, so e.g. filtering out a zero divisor prevents a division error.
fn mutate(df: &Frame, alias: &str, name: &str, op: &str, rhs: &Value, workers: usize) -> R<Value> {
    if alias.is_empty() || df.col(alias).is_ok() {
        return Err(format!("empty or duplicate column '{alias}'"));
    }
    if !matches!(op, "+" | "-" | "*" | "/" | "%") {
        return Err("invalid numeric operator".into());
    }
    let left = df.col(name)?;
    let other = if let Text(k) = rhs {
        Some(df.col(k)?)
    } else {
        rhs.num()?;
        None
    };
    if df.rows.is_none()
        && let Some(result) = dense(left, other.map(Rc::as_ref), rhs, op, workers)
    {
        let mut out = df.clone();
        out.columns.push((alias.into(), Rc::new(result)));
        return Ok(Value::Frame(Rc::new(out)));
    }
    let ints = matches!(left.as_ref(), Buffer::Int(_))
        && (matches!(rhs, Int(_)) || matches!(other.map(|x| x.as_ref()), Some(Buffer::Int(_))));
    let mut result = if ints {
        Buffer::Int(vec![0; left.len()])
    } else {
        Buffer::Real(vec![0.; left.len()])
    };
    for i in df.indices() {
        let a = left.get(i).unwrap();
        a.num()?;
        let b = other.map_or_else(|| rhs.clone(), |c| c.get(i).unwrap());
        b.num()?;
        let x = a
            .binary(op, b)
            .map_err(|e| format!("column '{alias}', source index {i}: {e}"))?;
        match &mut result {
            Buffer::Int(v) => v[i] = x.int()?,
            Buffer::Real(v) => v[i] = x.num()?,
            _ => unreachable!(),
        }
    }
    let mut out = df.clone();
    out.columns.push((alias.into(), Rc::new(result)));
    Ok(Value::Frame(Rc::new(out)))
}

fn export(df: &Frame, path: &str) -> R<Value> {
    use std::io::Write;
    let file = std::fs::File::create_new(path).map_err(|e| format!("{path}: {e}"))?;
    let mut out = std::io::BufWriter::new(file);
    let mut save = || -> std::io::Result<()> {
        let mut line = String::new();
        for (i, (k, _)) in df.columns.iter().enumerate() {
            if i != 0 {
                line.push(',')
            }
            data::csv_field(&mut line, k);
        }
        writeln!(out, "{line}\r")?;
        for index in df.indices() {
            line.clear();
            for (i, (_, c)) in df.columns.iter().enumerate() {
                use std::fmt::Write as _;
                if i != 0 {
                    line.push(',')
                }
                match c.get(index).unwrap() {
                    Value::Missing => {}
                    Text(s) => data::csv_field(&mut line, &s),
                    Int(x) => write!(line, "{x}").unwrap(),
                    Value::Bool(b) => write!(line, "{b}").unwrap(),
                    F64(x) if x.is_finite() => write!(line, "{x:?}").unwrap(),
                    Value::F32(x) if x.is_finite() => write!(line, "{x:?}").unwrap(),
                    _ => return Err(std::io::Error::other("CSV requires finite scalar values")),
                }
            }
            writeln!(out, "{line}\r")?;
        }
        out.flush()
    };

    if let Err(e) = save() {
        drop(out);
        let _ = std::fs::remove_file(path);
        return Err(format!("{path}: {e}"));
    }
    Ok(Value::Unit)
}

// Most dimension tables have a unique key. Allocate a list only for duplicates.
enum Matches {
    One(usize),
    Many(Vec<usize>),
}
impl Matches {
    fn push(&mut self, i: usize) {
        match self {
            Self::One(first) => *self = Self::Many(vec![*first, i]),
            Self::Many(v) => v.push(i),
        }
    }
    fn rows(&self) -> &[usize] {
        match self {
            Self::One(i) => std::slice::from_ref(i),
            Self::Many(v) => v,
        }
    }
}
struct JoinIndex<'a> {
    right: &'a Frame,
    names: Vec<String>,
    map: HashMap<Vec<Key>, Matches>,
    ints: Option<HashMap<(i64, i64), Matches>>,
}
// Missing key components never match, even if both sides are missing.
fn join_key(cols: &[&Buffer], i: usize, scratch: &mut Vec<Key>) -> R<bool> {
    scratch.clear();
    for c in cols {
        if matches!(c,Buffer::Mixed(v) if matches!(v[i],Value::Missing)) {
            return Ok(false);
        }
        scratch.push(key(c, i)?);
    }
    Ok(true)
}
fn gather(c: &Rc<Buffer>, ids: &[usize], nullable: bool) -> Rc<Buffer> {
    if !nullable && c.len() == ids.len() && ids.iter().copied().eq(0..ids.len()) {
        return c.clone();
    }
    let data = match c.as_ref() {
        Buffer::Categories(keys, dict) if !nullable => {
            Buffer::Categories(ids.iter().map(|&i| keys[i]).collect(), dict.clone())
        }
        Buffer::Int(v) if !nullable => Buffer::Int(ids.iter().map(|&i| v[i]).collect()),
        Buffer::Real(v) if !nullable => Buffer::Real(ids.iter().map(|&i| v[i]).collect()),
        _ => Buffer::Mixed(
            ids.iter()
                .map(|&i| c.get(i).unwrap_or(Value::Missing))
                .collect(),
        ),
    };
    Rc::new(data)
}
impl<'a> JoinIndex<'a> {
    fn new(args: &'a [Value]) -> R<Self> {
        let [Value::Frame(right), spec] = args else {
            return Err("join expects a DataFrame and key names".into());
        };
        let names = match spec {
            Text(k) => vec![k.to_string()],
            Array(xs) => xs
                .iter()
                .map(|x| text(&x).map(str::to_owned))
                .collect::<R<Vec<_>>>()?,
            _ => return Err("expected join key name".into()),
        };
        if names.is_empty() || names.iter().collect::<HashSet<_>>().len() != names.len() {
            return Err("expected distinct join keys".into());
        }
        let keys = names
            .iter()
            .map(|k| right.col(k).map(|c| c.as_ref()))
            .collect::<R<Vec<_>>>()?;
        // Single and two-part Int keys fit inline with no per-key allocation.
        let mut map = HashMap::<Vec<Key>, Matches>::new();
        let ints = if keys.len() <= 2 && keys.iter().all(|c| matches!(c, Buffer::Int(_))) {
            let mut fast = HashMap::<(i64, i64), Matches>::new();
            for i in right.indices() {
                let key = match keys.as_slice() {
                    [Buffer::Int(x)] => (x[i], 0),
                    [Buffer::Int(x), Buffer::Int(y)] => (x[i], y[i]),
                    _ => unreachable!(),
                };
                fast.entry(key)
                    .and_modify(|hits| hits.push(i))
                    .or_insert(Matches::One(i));
            }
            Some(fast)
        } else {
            let mut scratch = Vec::with_capacity(names.len());
            for i in right.indices() {
                if !join_key(&keys, i, &mut scratch)? {
                    continue;
                }
                if let Some(found) = map.get_mut(&scratch) {
                    found.push(i)
                } else {
                    map.insert(
                        std::mem::replace(&mut scratch, Vec::with_capacity(names.len())),
                        Matches::One(i),
                    );
                }
            }
            None
        };
        Ok(Self {
            right,
            names,
            map,
            ints,
        })
    }
    fn probe(&self, cols: &[&Buffer], i: usize, scratch: &mut Vec<Key>) -> R<Option<&Matches>> {
        if let Some(map) = &self.ints {
            let pair = match cols {
                [Buffer::Int(x)] => (x[i], 0),
                [Buffer::Int(x), Buffer::Int(y)] => (x[i], y[i]),
                _ => {
                    if !join_key(cols, i, scratch)? {
                        return Ok(None);
                    }
                    match scratch.as_slice() {
                        [Key::Int(x)] => (*x, 0),
                        [Key::Int(x), Key::Int(y)] => (*x, *y),
                        _ => return Ok(None),
                    }
                }
            };
            return Ok(map.get(&pair));
        }
        if join_key(cols, i, scratch)? {
            Ok(self.map.get(scratch))
        } else {
            Ok(None)
        }
    }
    fn apply(&self, op: &str, left: &Frame) -> R<Value> {
        let keys = self
            .names
            .iter()
            .map(|k| left.col(k).map(|c| c.as_ref()))
            .collect::<R<Vec<_>>>()?;
        let mut scratch = Vec::with_capacity(keys.len());
        let mut lhs = Vec::with_capacity(left.len().min(4096));
        let mut rhs = Vec::new();
        let probe_only = matches!(op, "semi_join" | "anti_join");
        for i in left.indices() {
            let matched = self.probe(&keys, i, &mut scratch)?;
            if probe_only {
                if matched.is_some() == (op == "semi_join") {
                    lhs.push(i)
                }
            } else if let Some(found) = matched {
                let hits = found.rows();
                lhs.try_reserve(hits.len())
                    .map_err(|_| "join result too large")?;
                rhs.try_reserve(hits.len())
                    .map_err(|_| "join result too large")?;
                lhs.extend(std::iter::repeat_n(i, hits.len()));
                rhs.extend_from_slice(hits);
            } else if op == "left_join" {
                lhs.push(i);
                rhs.push(usize::MAX);
            }
        }
        if probe_only {
            let mut result = left.clone();
            result.rows = Some(Rc::new(RowMap::Ids(lhs)));
            return Ok(Value::Frame(Rc::new(result)));
        }
        let mut columns = left
            .columns
            .iter()
            .map(|(k, c)| (k.clone(), gather(c, &lhs, false)))
            .collect::<Vec<_>>();
        for (name, col) in &self.right.columns {
            if self.names.contains(name) {
                continue;
            }
            let mut alias = name.clone();
            while columns.iter().any(|c| c.0 == alias) {
                alias.push_str("_right")
            }
            columns.push((alias, gather(col, &rhs, op == "left_join")));
        }
        Ok(Value::Frame(Rc::new(Frame {
            columns,
            rows: None,
            group: left.group.clone(),
        })))
    }
}
