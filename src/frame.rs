use super::*;
use Value::{Array, F64, Int, String as Text};
use cells::{Cells, Kind, Texts, csv_int};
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
    Categories(Vec<u16>, Words),
    Nullable(Kind, Vec<Value>),
    Skip,
    FixedInts(Vec<i64>),
    Empty,
    Ints(Vec<i64>),
    Reals(Vec<f64>),
    Strings(Vec<Value>, Words),
}
/// Different texts in the order they came, up to a number of them.
struct Words {
    all: Vec<Str>,
    places: Places,
    seed: u64,
}
impl Words {
    fn new() -> Self {
        Self {
            all: vec![],
            places: Places::default(),
            seed: seed(),
        }
    }
    /// The number of a text, unless there is no room for another one.
    fn id(&mut self, s: &str) -> Option<usize> {
        let hash = short::hash(s, self.seed);
        let known = |i: usize| short::same(self.all[i].as_bytes(), s.as_bytes());
        match self.places.find(hash, known) {
            Ok(i) => Some(i),
            Err(at) if self.all.len() < Texts::MOST && s.len() <= Texts::LONGEST => {
                self.places.add(at, hash);
                self.all.push(s.into());
                Some(self.all.len() - 1)
            }
            Err(_) => None,
        }
    }
    /// The text as a value, which shares its memory with the others like it.
    fn text(&mut self, s: &str) -> Value {
        Text(self.id(s).map_or_else(|| s.into(), |i| self.all[i].clone()))
    }
}
impl Builder {
    fn texts() -> Self {
        Self::Categories(vec![], Words::new())
    }
    /// What the next cells have to be, once that is known.
    fn kind(&self) -> Option<Kind> {
        Some(match self {
            Self::Empty => return None,
            Self::Skip => Kind::Skip,
            Self::Nullable(kind, _) => *kind,
            Self::Ints(_) => Kind::Number,
            Self::FixedInts(_) => Kind::Int,
            Self::Reals(_) => Kind::Real,
            Self::Categories(..) | Self::Strings(..) => Kind::Text,
        })
    }
    /// Makes room for this many values in all.
    fn reserve(&mut self, rows: usize) {
        match self {
            Self::Skip | Self::Empty => (),
            Self::Categories(v, _) => v.reserve_exact(rows.saturating_sub(v.len())),
            Self::Ints(v) | Self::FixedInts(v) => v.reserve_exact(rows.saturating_sub(v.len())),
            Self::Reals(v) => v.reserve_exact(rows.saturating_sub(v.len())),
            Self::Nullable(_, v) | Self::Strings(v, _) => {
                v.reserve_exact(rows.saturating_sub(v.len()))
            }
        }
    }
    /// Adds cells that were read together.
    fn extend(&mut self, cells: Cells) {
        match (&mut *self, cells) {
            (Self::Ints(v) | Self::FixedInts(v), Cells::Ints(x)) => v.extend(x),
            (Self::Ints(v), Cells::Reals(x)) => {
                let mut all = Vec::with_capacity(v.capacity().max(v.len() + x.len()));
                all.extend(v.iter().map(|x| *x as f64));
                all.extend(x);
                *self = Self::Reals(all)
            }
            (Self::Reals(v), Cells::Ints(x)) => v.extend(x.into_iter().map(|x| x as f64)),
            (Self::Reals(v), Cells::Reals(x)) => v.extend(x),
            (Self::Nullable(_, v), Cells::MaybeInts(x)) => {
                v.extend(x.into_iter().map(|x| x.map_or(Value::Missing, Int)))
            }
            (Self::Nullable(_, v), Cells::MaybeReals(x)) => {
                v.extend(x.into_iter().map(|x| x.map_or(Value::Missing, F64)))
            }
            (Self::Nullable(_, v), Cells::Texts(x)) => {
                let different: Vec<Str> = x.different.iter().map(|s| (&**s).into()).collect();
                let text = |s: Option<&Str>| s.map_or(Value::Missing, |s| Text(s.clone()));
                v.extend(x.ids.iter().map(|i| text(different.get(*i as usize))));
                v.extend(x.all.iter().map(|s| {
                    let s = s.as_deref();
                    s.map_or(Value::Missing, |s| Text(s.into()))
                }))
            }
            (Self::Categories(ids, words), Cells::Texts(x)) => {
                let numbers: Option<Vec<_>> = x
                    .different
                    .iter()
                    .map(|s| words.id(s).map(|i| i as u16))
                    .collect();
                if let Some(numbers) = numbers
                    && x.all.is_empty()
                {
                    ids.extend(x.ids.iter().map(|i| numbers[*i as usize]))
                } else {
                    self.spell();
                    self.extend(Cells::Texts(x))
                }
            }
            (Self::Strings(v, words), Cells::Texts(x)) => {
                let different: Vec<_> = x.different.iter().map(|s| words.text(s)).collect();
                v.extend(x.ids.iter().map(|i| different[*i as usize].clone()));
                v.extend(x.all.iter().flatten().map(|s| words.text(s)))
            }
            _ => (),
        }
    }
    /// A column with long or many different texts returns to plain values.
    fn spell(&mut self) {
        if let Self::Categories(ids, words) = self {
            let words = std::mem::replace(words, Words::new());
            let mut values = Vec::with_capacity(ids.capacity());
            values.extend(ids.iter().map(|&id| Text(words.all[id as usize].clone())));
            *self = Self::Strings(values, words)
        }
    }
    fn push(&mut self, s: &str) -> R<()> {
        let numeric = || s.trim().parse::<f64>().ok().filter(|x| x.is_finite());
        // An empty cell in a column of numbers is common, so say what to do about it.
        let bad = |expected: &str| {
            if matches!(s.trim(), "" | "NA") {
                "missing number, use read_csv_as or scan_csv_as with \"Int?\" or \"Float64?\""
                    .to_string()
            } else {
                expected.to_string()
            }
        };
        match self {
            Self::Nullable(kind, v) => {
                v.push(if cells::missing(s) {
                    Value::Missing
                } else {
                    match kind {
                        Kind::MaybeInt => Int(csv_int(s).ok_or("expected Int or NA")?),
                        Kind::MaybeReal => F64(numeric().ok_or("expected finite number or NA")?),
                        _ => Text(s.into()),
                    }
                });
            }
            Self::Skip => {}
            Self::FixedInts(v) => {
                v.push(csv_int(s).ok_or_else(|| {
                    bad("expected Int, use scan_csv_as with Float64 for decimals")
                })?)
            }
            Self::Empty => {
                let t = s.trim();
                if t.len() > 1 && t.starts_with('0') && t.bytes().all(|b| b.is_ascii_digit()) {
                    *self = Self::texts();
                } else if let Ok(i) = t.parse::<i64>() {
                    *self = Self::Ints(vec![i]);
                    return Ok(());
                } else if let Some(f) = numeric() {
                    *self = Self::Reals(vec![f]);
                    return Ok(());
                } else {
                    *self = Self::texts()
                }
                self.push(s)?
            }
            Self::Ints(v) => {
                if let Some(i) = csv_int(s) {
                    v.push(i)
                } else {
                    let f = numeric().ok_or_else(|| bad("expected finite number"))?;
                    let mut out: Vec<f64> = v.iter().map(|&x| x as f64).collect();
                    out.push(f);
                    *self = Self::Reals(out);
                }
            }
            Self::Reals(v) => v.push(numeric().ok_or_else(|| bad("expected finite number"))?),
            Self::Categories(ids, words) => {
                if let Some(id) = words.id(s) {
                    ids.push(id as u16)
                } else {
                    self.spell();
                    self.push(s)?
                }
            }
            Self::Strings(v, words) => v.push(words.text(s)),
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
            Self::Categories(ids, words) => Buffer::Categories(ids, Rc::new(words.all)),
        })
    }
}
/// Finds the fields of a complete record: where each starts and ends, and whether it has
/// doubled quotes. Gives false for anything unusual, which the strict reader then explains.
fn split(line: &str, parts: &mut Vec<(usize, usize, bool)>) -> bool {
    parts.clear();
    let line = line.strip_suffix('\n').unwrap_or(line);
    let line = line.strip_suffix('\r').unwrap_or(line).as_bytes();
    if line.starts_with(b"\xef\xbb\xbf") {
        return false;
    }
    let mut at = 0;
    loop {
        if line.get(at) == Some(&b'"') {
            let start = at + 1;
            let mut doubled = false;
            at = start;
            loop {
                let Some(next) = line[at..].iter().position(|&b| b == b'"') else {
                    return false;
                };
                at += next + 1;
                if line.get(at) != Some(&b'"') {
                    break;
                }
                doubled = true;
                at += 1
            }
            parts.push((start, at - 1, doubled))
        } else {
            let start = at;
            while let Some(b) = line.get(at) {
                match b {
                    b',' => break,
                    b'"' | b'\r' | b'\n' => return false,
                    _ => at += 1,
                }
            }
            parts.push((start, at, false))
        }
        match line.get(at) {
            None => return true,
            Some(b',') => at += 1,
            Some(_) => return false,
        }
    }
}
// Most records borrow fields from a reusable line. Delegate quoted records
// (including embedded newlines and escaped quotes) to Tai's strict CSV reader.
fn take_batch(cols: &mut [(String, Builder)]) -> R<Value> {
    let mut output = Vec::new();
    for (name, col) in cols {
        let next = match col {
            Builder::Nullable(kind, _) => Builder::Nullable(*kind, vec![]),
            Builder::Skip => continue,
            Builder::Empty => Builder::Empty,
            Builder::Ints(_) | Builder::FixedInts(_) => Builder::FixedInts(Vec::new()),
            Builder::Reals(_) => Builder::Reals(Vec::new()),
            Builder::Strings(..) | Builder::Categories(..) => Builder::texts(),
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
            "Int?" => Builder::Nullable(Kind::MaybeInt, vec![]),
            "Float64?" => Builder::Nullable(Kind::MaybeReal, vec![]),
            "String?" => Builder::Nullable(Kind::MaybeText, vec![]),
            "Int" => Builder::FixedInts(vec![]),
            "Float64" => Builder::Reals(vec![]),
            "String" => Builder::texts(),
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
fn read(path: &str, schema: Option<&Fields>, workers: usize) -> R<Value> {
    let mut result = None;
    batches(path, None, schema, workers, |v| {
        result = Some(v);
        Ok(())
    })?;
    result.ok_or("expected a CSV header".into())
}
fn batches(
    path: &str,
    plan: Option<&Scan>,
    schema: Option<&Fields>,
    workers: usize,
    consume: impl FnMut(Value) -> R<()>,
) -> R<()> {
    let file = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let length = file.metadata().map_or(0, |x| x.len() as usize);
    // Several cores need large blocks. Batches are small, and there a block is one of the
    // few things in memory.
    let block = match plan {
        None => (length + 1).clamp(1 << 16, 1 << 22),
        Some(_) => 1 << 17,
    };
    let reader = std::io::BufReader::with_capacity(block, file);
    records(reader, length, 0, plan, schema, workers, consume)
}
/// `careful` says how many bytes to read record by record before trying many at once.
fn records(
    mut reader: std::io::BufReader<impl std::io::Read>,
    length: usize,
    mut careful: usize,
    plan: Option<&Scan>,
    schema: Option<&Fields>,
    workers: usize,
    mut consume: impl FnMut(Value) -> R<()>,
) -> R<()> {
    let mut done = 0;
    let mut line = String::new();
    let mut parts = vec![];
    // Spreadsheets often save Thai text in another encoding.
    let unread = |e: std::io::Error, rec: usize| match e.kind() {
        std::io::ErrorKind::InvalidData => {
            format!("CSV record {rec} is not UTF-8 text, save the file as CSV UTF-8")
        }
        _ => e.to_string(),
    };
    let mut rec = 0usize;
    let mut cols: Vec<(String, Builder)> = vec![];
    loop {
        // The first record says what the columns hold.
        if rec > 1 && careful == 0 {
            let kinds = cols
                .iter()
                .map(|(_, col)| col.kind())
                .collect::<Option<Vec<_>>>();
            let bytes = reader.fill_buf().map_err(|e| e.to_string())?;
            let bytes = &bytes[..cells::complete(bytes)];
            if let Some(kinds) = kinds
                && !bytes.is_empty()
            {
                // Batches have a certain number of records.
                let left = BATCH - (rec - 1) % BATCH;
                let pieces = if plan.is_some() {
                    cells::parse(bytes, &kinds, left).into_iter().collect()
                } else {
                    cells::pieces(bytes, &kinds, workers)
                };
                let mut size = 0;
                for piece in pieces {
                    // The column got decimals in an earlier piece. They have such a zero.
                    let changed = |((_, col), kind): (&(String, Builder), &Kind)| {
                        *kind == Kind::Number && matches!(col, Builder::Reals(_))
                    };
                    if piece.minus && cols.iter().zip(&kinds).any(changed) {
                        break;
                    }
                    for ((_, col), cells) in cols.iter_mut().zip(piece.columns) {
                        col.extend(cells)
                    }
                    size += piece.size;
                    rec += piece.rows
                }
                if plan.is_none() || size == 0 {
                    careful = bytes.len() - size
                }
                if plan.is_none() && done == 0 && size > 0 && length > size {
                    // Growing step by step would copy the columns and take twice the room.
                    let rows = rec as f64 * (length as f64 / size as f64) * 1.01;
                    cols.iter_mut()
                        .for_each(|(_, col)| col.reserve(rows as usize))
                }
                done += size;
                reader.consume(size);
                if plan.is_some() && size > 0 && (rec - 1).is_multiple_of(BATCH) {
                    consume(take_batch(&mut cols)?)?
                }
                if size > 0 {
                    continue;
                }
            }
        }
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
                careful = careful.saturating_sub(end);
                reader.consume(end);
                continue;
            }
        }
        line.clear();
        if reader
            .read_line(&mut line)
            .map_err(|e| unread(e, rec + 1))?
            == 0
        {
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
                if reader.read_line(&mut line).map_err(|e| unread(e, rec))? == 0 {
                    return Err(format!("unclosed quote at record {rec}"));
                }
                quotes += line[start..].matches('"').count();
            }
            if split(&line, &mut parts) {
                for &(start, end, doubled) in &parts {
                    let item = &line[start..end];
                    if doubled {
                        field(&item.replace("\"\"", "\""))?
                    } else {
                        field(item)?
                    }
                }
            } else {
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
        careful = careful.saturating_sub(line.len());
        if rec == 1
            && let Some(types) = schema
        {
            configure(
                &mut cols,
                &Scan {
                    path: "".into(),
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
            // Made only when needed: this runs for every row.
            .ok_or_else(|| "unordered value".into()),
    }
}
/// Checks that a column can be sorted: all text, or all numbers, apart from missing values.
fn comparable(c: &Buffer, ids: &[usize]) -> R<()> {
    let Buffer::Mixed(v) = c else { return Ok(()) };
    let mut present = ids
        .iter()
        .map(|&i| &v[i])
        .filter(|x| !matches!(x, Value::Missing) && !matches!(x, F64(n) if n.is_nan()));
    if let Some(first) = present.next() {
        compare(first, first)?;
        for x in present {
            compare(first, x)?;
        }
    }
    Ok(())
}
/// Sorts rows by a comparable column and keeps the order of equal ones, so sorting by the
/// last column first sorts by several. Missing values come last, also from high to low,
/// and so does NaN, whose sign differs between processors.
fn sort(c: &Buffer, down: bool, ids: &mut Vec<usize>) {
    const SIGN: u64 = 1 << 63;
    // Numbers without a sign that are in the same order. Zero has one place.
    let int = |x: i64| x as u64 ^ SIGN;
    let real = |x: f64| {
        let bits = (x + 0.).to_bits();
        if bits & SIGN == 0 { bits | SIGN } else { !bits }
    };
    let mut missing = vec![];
    let mut rows: Vec<(u64, usize)> = Vec::with_capacity(ids.len());
    match c {
        Buffer::Int(v) => rows.extend(ids.iter().map(|&i| (int(v[i]), i))),
        Buffer::Real(v) => {
            for &i in ids.iter() {
                if v[i].is_nan() {
                    missing.push(i)
                } else {
                    rows.push((real(v[i]), i))
                }
            }
        }
        Buffer::Categories(keys, dict) => {
            let mut sorted: Vec<_> = (0..dict.len()).collect();
            sorted.sort_by(|&a, &b| dict[a].cmp(&dict[b]));
            let mut rank = vec![0; dict.len()];
            for pair in sorted.windows(2) {
                // The same text can be in a dictionary twice.
                rank[pair[1]] = rank[pair[0]] + u64::from(dict[pair[0]] != dict[pair[1]])
            }
            rows.extend(ids.iter().map(|&i| (rank[keys[i] as usize], i)))
        }
        Buffer::Mixed(v) => {
            let whole = ids.iter().all(|&i| matches!(v[i], Int(_) | Value::Missing));
            let mut other = vec![];
            for &i in ids.iter() {
                match &v[i] {
                    Value::Missing => missing.push(i),
                    Int(x) if whole => rows.push((int(*x), i)),
                    x => match x.num() {
                        Ok(x) if x.is_nan() => missing.push(i),
                        Ok(x) => rows.push((real(x), i)),
                        Err(_) => other.push(i),
                    },
                }
            }
            if !other.is_empty() {
                other.sort_by(|&i, &j| {
                    let (a, b) = if down { (j, i) } else { (i, j) };
                    compare(&v[a], &v[b]).unwrap()
                });
                other.extend(missing);
                *ids = other;
                return;
            }
        }
    }
    rows.sort_by_key(|&(key, _)| if down { !key } else { key });
    ids.clear();
    ids.extend(rows.into_iter().map(|(_, i)| i));
    ids.extend(missing)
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

// A missing value is neither equal to, unlike, above nor below anything, so its row is left out.
fn filter(df: &Frame, key: &str, op: &str, rhs: &Value, workers: usize) -> R<RowMap> {
    let c = df.col(key)?;
    if matches!(rhs, Value::Missing) {
        return Err(format!(
            "nothing equals a missing value, use drop_na({key}) or is_na"
        ));
    }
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
    use std::cmp::Ordering;
    let keep: fn(Ordering) -> bool = match op {
        ">" => Ordering::is_gt,
        ">=" => Ordering::is_ge,
        "<" => Ordering::is_lt,
        "<=" => Ordering::is_le,
        "==" => Ordering::is_eq,
        "!=" => Ordering::is_ne,
        _ => return Err("invalid comparison".into()),
    };
    let mut rows = Vec::new();
    let mut add = |i: usize, order: Ordering| {
        if keep(order) {
            rows.push(i)
        }
    };
    match (c.as_ref(), rhs) {
        (Buffer::Int(v), Int(x)) => df.indices().for_each(|i| add(i, v[i].cmp(x))),
        (Buffer::Mixed(v), _) => {
            for i in df.indices() {
                if !matches!(v[i], Value::Missing) {
                    add(i, compare(&v[i], rhs)?)
                }
            }
        }
        // Each text of a dictionary is compared once.
        (Buffer::Categories(keys, dict), Text(x)) => {
            let orders: Vec<_> = dict.iter().map(|text| text.cmp(x)).collect();
            df.indices().for_each(|i| add(i, orders[keys[i] as usize]))
        }
        _ => {
            for i in df.indices() {
                add(i, compare(&c.get(i).unwrap(), rhs)?)
            }
        }
    }
    Ok(RowMap::Ids(rows))
}
#[derive(Hash, PartialEq, Eq)]
enum Key {
    Int(i64),
    Text(Str),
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
    batches(&plan.path, Some(plan), None, 1, |mut batch| {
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
        ("scan_csv_as", [Text(path), Value::Dict(schema)]) => {
            return Ok(Value::Scan(Rc::new(Scan {
                path: path.clone(),
                schema: schema.as_ref().clone(),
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
        ("read_csv_as", [Text(path), Value::Dict(schema)]) => {
            return read(path, Some(schema), workers);
        }
        ("read_csv", [Text(path)]) => return read(path, None, workers),
        ("dataframe", [Value::Dict(d)]) => {
            return frame(
                d.iter()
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
                    .map(|(n, _)| Text(n.as_str().into()))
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
            if let Buffer::Mixed(values) = col.as_ref() {
                // One decimal makes all of the column decimals, also in a part of a
                // file where nothing is missing.
                let decimal = matches!(replacement, F64(_) | Value::F32(_))
                    || values.iter().any(|v| matches!(v, F64(_)));
                let widen = |v: &Value| match v {
                    Int(_) | Value::F32(_) if decimal => F64(v.num().unwrap()),
                    _ => v.clone(),
                };
                let fill = widen(replacement);
                let filled = values
                    .iter()
                    .map(|v| match v {
                        Value::Missing => fill.clone(),
                        _ => widen(v),
                    })
                    .collect::<Vec<_>>();
                result.columns.iter_mut().find(|c| c.0 == **k).unwrap().1 = Rc::new(filled.into());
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
        // A column, or several in an Array, where an Array with one column in it is
        // sorted from high to low.
        ("arrange", [keys]) => {
            let mut cols = vec![];
            let mut add = |item: &Value| {
                let (name, down) = match item {
                    Array(one) if one.len() == 1 => (one.get(0).unwrap(), true),
                    _ => (item.clone(), false),
                };
                cols.push((df.col(text(&name)?)?.as_ref(), down));
                Ok::<_, String>(())
            };
            match keys {
                Array(keys) => keys.iter().try_for_each(|key| add(&key))?,
                _ => add(keys)?,
            }
            if cols.is_empty() {
                return Err("arrange needs columns".into());
            }
            let mut ids = df.indices().collect::<Vec<_>>();
            for (col, _) in &cols {
                comparable(col, &ids)?
            }
            for (col, down) in cols.iter().rev() {
                sort(col, *down, &mut ids)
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
    // A column of whole numbers stays one when some are missing. With a decimal
    // anywhere in it, all of it counts as decimals.
    let whole = |c: &Buffer| match c {
        Buffer::Int(_) => true,
        Buffer::Mixed(v) => df
            .indices()
            .all(|i| matches!(v[i], Int(_) | Value::Missing)),
        _ => false,
    };
    let widen = |x: Value, whole: bool| match x {
        Int(n) if !whole => F64(n as f64),
        x => x,
    };
    let (left_whole, right_whole) = (
        whole(left),
        other.map_or(matches!(rhs, Int(_)), |c| whole(c)),
    );
    let ints = left_whole && right_whole;
    let mut result = if ints {
        Buffer::Int(vec![0; left.len()])
    } else {
        Buffer::Real(vec![0.; left.len()])
    };
    let symbol = op.as_bytes()[0];
    // Rows whose result is missing, because a value it needs is missing.
    let mut missing = vec![];
    for i in df.indices() {
        let a = left.get(i).unwrap();
        let b = other.map_or_else(|| rhs.clone(), |c| c.get(i).unwrap());
        if matches!(a, Value::Missing) || matches!(b, Value::Missing) {
            missing.push(i);
            continue;
        }
        a.num()?;
        b.num()?;
        let (a, b) = (widen(a, left_whole), widen(b, right_whole));
        let x = match (symbol, &a, &b) {
            (b'+', F64(x), F64(y)) => F64(x + y),
            (b'-', F64(x), F64(y)) => F64(x - y),
            (b'*', F64(x), F64(y)) => F64(x * y),
            _ => a
                .binary(op, b)
                .map_err(|e| format!("column '{alias}', source index {i}: {e}"))?,
        };
        match &mut result {
            Buffer::Int(v) => v[i] = x.int()?,
            Buffer::Real(v) => v[i] = x.num()?,
            _ => unreachable!(),
        }
    }
    if !missing.is_empty() {
        let mut values: Vec<_> = result.iter().collect();
        for i in missing {
            values[i] = Value::Missing
        }
        result = Buffer::Mixed(values)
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
#[cfg(test)]
mod tests {
    use super::*;
    // Whatever the quick reader accepts, the strict one reads as the same fields.
    #[test]
    fn quick_records_match_strict_ones() {
        let mut seed = 5u64;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let mut parts = vec![];
        let mut taken = 0;
        for _ in 0..200_000 {
            let mut line = String::new();
            for _ in 0..next(9) {
                line += ["\"", "\"", ",", "a", "ก", "\r", "\n", "\u{feff}", "\"\""][next(9)]
            }
            line += ["", "\n", "\r\n"][next(3)];
            if line.trim_end_matches(['\r', '\n']).is_empty() || !split(&line, &mut parts) {
                continue;
            }
            let quick: Vec<_> = parts
                .iter()
                .map(|&(a, b, doubled)| match doubled {
                    true => line[a..b].replace("\"\"", "\""),
                    false => line[a..b].to_string(),
                })
                .collect();
            let strict: Vec<_> = data::records(line.as_bytes()).unwrap().collect();
            let [Ok(Array(strict))] = strict.as_slice() else {
                panic!("{line:?}")
            };
            let strict: Vec<_> = strict
                .iter()
                .map(|v| text(&v).unwrap().to_string())
                .collect();
            assert_eq!(quick, strict, "{line:?}");
            taken += 1
        }
        assert!(taken > 10_000, "{taken}")
    }
    // Reading many records at once gives the same values, kinds of columns and errors as
    // reading one after the other.
    #[test]
    fn many_records_match_single_ones() {
        let mut seed = 11u64;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        fn show(x: &Value) -> String {
            match x {
                F64(x) => format!("{:x}", x.to_bits()),
                Text(s) => format!("{:?}", s.as_str()),
                x => format!("{x}"),
            }
        }
        const TYPES: [&str; 7] = [
            "", "Int", "Float64", "String", "Int?", "Float64?", "String?",
        ];
        const ODD: [&str; 24] = [
            "-0",
            "+7",
            " 12 ",
            "007",
            "NA",
            "",
            "-0.0",
            "1e3",
            ".5",
            "5.",
            "\"\"",
            "\"3\"",
            "\"-0\"",
            "9223372036854775807",
            "9223372036854775808",
            "123456789012345678901.5",
            "\"a,b\"",
            "\"a\"\"b\"",
            "\"two\nlines\"",
            "\"cr\r\nlf\"",
            "nan",
            "ก",
            "\" x\"",
            "0.30000000000000004",
        ];
        const BAD: [&str; 5] = ["a\"b", "\"open", "\"a\"b", "\r", "1,1"];
        let (mut fine, mut wrong) = (0, 0);
        for round in 0..6000 {
            // Types that mostly suit the values: numbers, decimals and two sorts of texts.
            let kinds: Vec<_> = (0..1 + next(4))
                .map(|_| match (next(4), next(12)) {
                    (values, 0) => (next(7), values),
                    (0, kind) => ([0, 1, 4, 2, 5][kind % 5], 0),
                    (1, kind) => ([0, 2, 5][kind % 3], 1),
                    (values, kind) => ([0, 3, 6][kind % 3], values),
                })
                .collect();
            let names: Vec<_> = (0..kinds.len()).map(|i| format!("c{i}")).collect();
            let mut file = names.join(",") + "\n";
            let (odd, end) = ([0, 40, 400][next(3)], ["\n", "\r\n"][next(2)]);
            let different = [3, 90][next(2)];
            for _ in 0..next(120) {
                for (i, (_, values)) in kinds.iter().enumerate() {
                    let n = next(100_000) as i64 - 50_000;
                    file += if i > 0 { "," } else { "" };
                    file += &match (odd > 0 && next(odd) == 0, values) {
                        (true, _) if next(40) == 0 => BAD[next(BAD.len())].into(),
                        (true, _) if next(9) == 0 => "ย".repeat(next(90)),
                        (true, _) => ODD[next(ODD.len())].into(),
                        (_, 0) => n.to_string(),
                        (_, 1) => format!("{:.*}", next(5), n as f64 / 1000.),
                        (_, 2) => format!("\"ชื่อ {}\"", next(different)),
                        _ => format!("t{}{}", next(different), "x".repeat(next(9))),
                    }
                }
                file += end;
            }
            if next(4) == 0 {
                file.pop();
            }
            let typed = kinds.iter().zip(&names).filter(|((t, _), _)| *t > 0);
            let schema: Fields = typed
                .map(|((t, _), name)| (name.as_str().into(), Text(TYPES[*t].into())))
                .collect();
            let plan = Scan {
                path: "".into(),
                schema: schema.clone(),
                steps: vec![],
            };
            let batches = round % 3 == 0;
            let mut read = |careful: usize| {
                let mut out = String::new();
                let reader = std::io::BufReader::with_capacity(1 + next(900), file.as_bytes());
                let done = records(
                    reader,
                    file.len(),
                    careful,
                    batches.then_some(&plan),
                    (!batches).then_some(&schema),
                    1 + next(4),
                    |x| {
                        let Value::Frame(df) = x else { panic!() };
                        for (name, c) in &df.columns {
                            out += &format!("{name} {}:", c.len());
                            out += match **c {
                                Buffer::Int(_) => "whole",
                                Buffer::Real(_) => "real",
                                Buffer::Mixed(_) => "mixed",
                                Buffer::Categories(..) => "texts",
                            };
                            c.iter().for_each(|x| out += &format!(" {}", show(&x)));
                        }
                        Ok(())
                    },
                );
                (done, out)
            };
            let (many, single) = (read(0), read(usize::MAX));
            assert_eq!(many, single, "{file:?}");
            *(if many.0.is_ok() {
                &mut fine
            } else {
                &mut wrong
            }) += 1
        }
        assert!(fine > 2000 && wrong > 500, "{fine} {wrong}")
    }
}
