use super::*;
use Value::{Array, F64, Int, String as Text};
use cells::{Cells, Kind, Texts, csv_int};
use groups::{Matches, NONE, Reduction, Rows};
use std::borrow::Cow;
use std::collections::HashSet;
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
        "write_csv" | "overwrite_csv" => (&["DataFrame", "String"], "Unit"),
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
            return Err(format!(
                "length mismatch in '{key}': it has {} values, '{}' has {}",
                col.len(),
                cols[0].0,
                first.len()
            ));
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
    Skip,
    Empty,
    /// Nothing but missing values so far, and whether each was written as `NA`.
    Blank(Vec<bool>),
    /// Numbers of a column whose type nobody gave: a decimal or a missing one is fine.
    Ints(Vec<i64>),
    Reals(Vec<f64>),
    SomeInts(Vec<i64>),
    /// Those of the type that the program or the first part of the file says.
    FixedInts(Vec<i64>),
    FixedReals(Vec<f64>),
    MaybeInts(Vec<i64>),
    /// The same with the one whole number that stands for a missing value.
    AnyInts(Vec<Value>),
    MaybeReals(Vec<f64>),
    /// And whether some may be missing.
    Categories(Vec<u16>, Words, bool),
    Strings(Vec<Value>, Words, bool),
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
    fn texts(maybe: bool) -> Self {
        Self::Categories(vec![], Words::new(), maybe)
    }
    /// An empty cell in a column of text is an empty text.
    fn blank_texts(cells: &[bool]) -> Self {
        let mut all = Self::texts(false);
        for na in cells {
            _ = all.push(if *na { "NA" } else { "" })
        }
        all
    }
    /// What the next cells have to be, once that is known.
    fn kind(&self) -> Option<Kind> {
        Some(match self {
            Self::Empty => return None,
            Self::Skip => Kind::Skip,
            Self::Blank(_) => Kind::Blank,
            Self::Ints(_) => Kind::Number,
            Self::FixedInts(_) => Kind::Int,
            Self::Reals(_) | Self::FixedReals(_) => Kind::Real,
            Self::SomeInts(_) | Self::MaybeInts(_) | Self::AnyInts(_) => Kind::MaybeInt,
            Self::MaybeReals(_) => Kind::MaybeReal,
            Self::Categories(_, _, true) | Self::Strings(_, _, true) => Kind::MaybeText,
            Self::Categories(..) | Self::Strings(..) => Kind::Text,
        })
    }
    /// Makes room for this many values in all.
    fn reserve(&mut self, rows: usize) {
        match self {
            Self::Skip | Self::Empty | Self::Blank(_) => (),
            Self::Categories(v, ..) => v.reserve_exact(rows.saturating_sub(v.len())),
            Self::Ints(v) | Self::FixedInts(v) | Self::SomeInts(v) | Self::MaybeInts(v) => {
                v.reserve_exact(rows.saturating_sub(v.len()))
            }
            Self::Reals(v) | Self::FixedReals(v) | Self::MaybeReals(v) => {
                v.reserve_exact(rows.saturating_sub(v.len()))
            }
            Self::AnyInts(v) | Self::Strings(v, ..) => {
                v.reserve_exact(rows.saturating_sub(v.len()))
            }
        }
    }
    /// Adds some of the cells that were read together.
    fn extend(&mut self, cells: &Cells, rows: std::ops::Range<usize>) {
        match (&mut *self, cells) {
            (Self::Ints(v) | Self::FixedInts(v), Cells::Ints(x))
            | (Self::SomeInts(v) | Self::MaybeInts(v), Cells::MaybeInts(x)) => {
                v.extend_from_slice(&x[rows])
            }
            (Self::Blank(v), Cells::Blank(x)) => v.extend_from_slice(&x[rows]),
            (Self::Ints(v), Cells::Reals(x)) => {
                let mut all = Vec::with_capacity(v.capacity().max(v.len() + rows.len()));
                all.extend(v.iter().map(|x| *x as f64));
                all.extend_from_slice(&x[rows]);
                *self = Self::Reals(all)
            }
            (Self::Reals(v), Cells::Ints(x)) => v.extend(x[rows].iter().map(|x| *x as f64)),
            (Self::Reals(v) | Self::FixedReals(v), Cells::Reals(x))
            | (Self::MaybeReals(v), Cells::MaybeReals(x)) => v.extend_from_slice(&x[rows]),
            (Self::AnyInts(v), Cells::MaybeInts(x)) => v.extend(x[rows].iter().map(|x| match *x {
                NO_INT => Value::Missing,
                x => Int(x),
            })),
            (Self::Categories(ids, words, _), Cells::Texts(x)) => {
                let numbers: Option<Vec<_>> = x
                    .different
                    .iter()
                    .map(|s| words.id(s).map(|i| i as u16))
                    .collect();
                if let Some(numbers) = numbers
                    && x.all.is_empty()
                {
                    // Not one of them: it is missing.
                    let number = |i: &u16| numbers.get(*i as usize).copied().unwrap_or(NO_TEXT);
                    ids.extend(x.ids[rows].iter().map(number))
                } else {
                    self.spell();
                    self.extend(cells, rows)
                }
            }
            (Self::Strings(v, words, _), Cells::Texts(x)) if x.all.is_empty() => {
                let different: Vec<_> = x.different.iter().map(|s| words.text(s)).collect();
                let text = |i: &u16| different.get(*i as usize).cloned();
                v.extend(
                    x.ids[rows]
                        .iter()
                        .map(|i| text(i).unwrap_or(Value::Missing)),
                )
            }
            (Self::Strings(v, words, _), Cells::Texts(x)) => {
                let mut text = |s: &str| words.text(s);
                for s in &x.all[rows] {
                    v.push(s.as_deref().map_or(Value::Missing, &mut text))
                }
            }
            _ => (),
        }
    }
    /// A column with long or many different texts returns to plain values.
    fn spell(&mut self) {
        if let Self::Categories(ids, words, maybe) = self {
            let words = std::mem::replace(words, Words::new());
            let mut values = Vec::with_capacity(ids.capacity());
            let text = |id: &u16| words.all.get(*id as usize).map(|s| Text(s.clone()));
            values.extend(ids.iter().map(|id| text(id).unwrap_or(Value::Missing)));
            *self = Self::Strings(values, words, *maybe)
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
        // A column of numbers has a text in it.
        let odd = || {
            let shown: String = s.trim().chars().take(24).collect();
            format!("expected a number, got '{shown}', use read_csv_as with \"String\" for text")
        };
        match self {
            Self::Ints(v) if cells::missing(s) => {
                let mut all = std::mem::take(v);
                // The one whole number that stands for a missing one.
                if all.contains(&NO_INT) {
                    let all = all.into_iter().map(Int);
                    *self = Self::AnyInts(all.chain([Value::Missing]).collect())
                } else {
                    all.push(NO_INT);
                    *self = Self::SomeInts(all)
                }
            }
            Self::Reals(v) if cells::missing(s) => {
                let mut all = std::mem::take(v);
                all.push(NO_REAL);
                *self = Self::MaybeReals(all)
            }
            Self::SomeInts(v) if !cells::missing(s) && csv_int(s).is_none() => {
                let x = numeric().ok_or_else(odd)?;
                let decimal = |x: &i64| if *x == NO_INT { NO_REAL } else { *x as f64 };
                *self = Self::MaybeReals(v.iter().map(decimal).chain([x]).collect())
            }
            Self::Blank(v) if cells::missing(s) => v.push(!s.is_empty()),
            Self::Blank(v) => {
                let before = std::mem::take(v);
                *self = Self::Empty;
                self.push(s)?;
                *self = match self {
                    Self::Ints(x) if x[0] != NO_INT => {
                        let mut all = vec![NO_INT; before.len()];
                        all.push(x[0]);
                        Self::SomeInts(all)
                    }
                    Self::Ints(x) => {
                        let mut all = vec![Value::Missing; before.len()];
                        all.push(Int(x[0]));
                        Self::AnyInts(all)
                    }
                    Self::Reals(x) => {
                        let mut all = vec![NO_REAL; before.len()];
                        all.push(x[0]);
                        Self::MaybeReals(all)
                    }
                    _ => {
                        let mut all = Self::blank_texts(&before);
                        all.push(s)?;
                        all
                    }
                }
            }
            Self::SomeInts(v) | Self::MaybeInts(v) => match cells::missing(s) {
                true => v.push(NO_INT),
                false => match csv_int(s).ok_or("expected Int or NA")? {
                    NO_INT => {
                        let all = Buffer::MaybeInt(std::mem::take(v));
                        let one = std::iter::once(Int(NO_INT));
                        *self = Self::AnyInts(all.iter().chain(one).collect())
                    }
                    x => v.push(x),
                },
            },
            Self::AnyInts(v) => v.push(match cells::missing(s) {
                true => Value::Missing,
                false => Int(csv_int(s).ok_or("expected Int or NA")?),
            }),
            Self::MaybeReals(v) => v.push(match cells::missing(s) {
                true => NO_REAL,
                false => numeric().ok_or("expected finite number or NA")?,
            }),
            Self::Skip => {}
            Self::FixedInts(v) => {
                v.push(csv_int(s).ok_or_else(|| {
                    bad("expected Int, use scan_csv_as with Float64 for decimals")
                })?)
            }
            Self::Empty if cells::missing(s) => *self = Self::Blank(vec![!s.is_empty()]),
            Self::Empty => {
                let t = s.trim();
                if t.len() > 1 && t.starts_with('0') && t.bytes().all(|b| b.is_ascii_digit()) {
                    *self = Self::texts(false);
                } else if let Ok(i) = t.parse::<i64>() {
                    *self = Self::Ints(vec![i]);
                    return Ok(());
                } else if let Some(f) = numeric() {
                    *self = Self::Reals(vec![f]);
                    return Ok(());
                } else {
                    *self = Self::texts(false)
                }
                self.push(s)?
            }
            Self::Ints(v) => {
                if let Some(i) = csv_int(s) {
                    v.push(i)
                } else {
                    let f = numeric().ok_or_else(odd)?;
                    let mut out: Vec<f64> = v.iter().map(|&x| x as f64).collect();
                    out.push(f);
                    *self = Self::Reals(out);
                }
            }
            Self::Reals(v) => v.push(numeric().ok_or_else(odd)?),
            Self::FixedReals(v) => v.push(numeric().ok_or_else(|| bad("expected finite number"))?),
            Self::Categories(ids, _, true) if cells::missing(s) => ids.push(NO_TEXT),
            Self::Strings(v, _, true) if cells::missing(s) => v.push(Value::Missing),
            Self::Categories(ids, words, _) => {
                if let Some(id) = words.id(s) {
                    ids.push(id as u16)
                } else {
                    self.spell();
                    self.push(s)?
                }
            }
            Self::Strings(v, words, _) => v.push(words.text(s)),
        }
        Ok(())
    }
    fn finish(self) -> Rc<Buffer> {
        Rc::new(match self {
            Self::Skip => unreachable!(),
            Self::Empty => Buffer::Mixed(vec![]),
            Self::Blank(v) => return Self::blank_texts(&v).finish(),
            Self::Ints(v) | Self::FixedInts(v) => Buffer::Int(v),
            Self::Reals(v) | Self::FixedReals(v) => Buffer::Real(v),
            Self::SomeInts(v) | Self::MaybeInts(v) => Buffer::MaybeInt(v),
            Self::MaybeReals(v) => Buffer::MaybeReal(v),
            Self::AnyInts(v) | Self::Strings(v, ..) => Buffer::Mixed(v),
            Self::Categories(ids, words, false) => Buffer::Categories(ids, Rc::new(words.all)),
            Self::Categories(ids, words, true) => Buffer::MaybeCategories(ids, Rc::new(words.all)),
        })
    }
}
/// Finds the fields of a complete record: where each starts and ends, and whether it has
/// doubled quotes. Gives false for anything unusual, which the strict reader then explains.
fn split(line: &str, parts: &mut Vec<(usize, usize, bool)>) -> bool {
    parts.clear();
    let line = line.strip_suffix('\n').unwrap_or(line);
    let line = line.strip_suffix('\r').unwrap_or(line).as_bytes();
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
            Builder::Skip => continue,
            Builder::Empty => Builder::Empty,
            Builder::Ints(_) | Builder::FixedInts(_) => Builder::FixedInts(Vec::new()),
            Builder::Reals(_) | Builder::FixedReals(_) => Builder::FixedReals(Vec::new()),
            Builder::Blank(_) => Builder::texts(false),
            Builder::SomeInts(_) | Builder::MaybeInts(_) | Builder::AnyInts(_) => {
                Builder::MaybeInts(Vec::new())
            }
            Builder::MaybeReals(_) => Builder::MaybeReals(Vec::new()),
            Builder::Categories(.., maybe) | Builder::Strings(.., maybe) => Builder::texts(*maybe),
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
            "Int?" => Builder::MaybeInts(vec![]),
            "Float64?" => Builder::MaybeReals(vec![]),
            "String?" => Builder::texts(true),
            "Int" => Builder::FixedInts(vec![]),
            "Float64" => Builder::FixedReals(vec![]),
            "String" => Builder::texts(false),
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
    allow::read(path)?;
    let file = std::fs::File::open(path).map_err(|e| format!("{path}: {}", reason(&e)))?;
    let length = file.metadata().map_or(0, |x| x.len() as usize);
    // Several cores need large blocks. For batches a block is one of the few things in
    // memory, and for a small file it is a large part of it.
    let most = match plan {
        None => (length / 16).clamp(1 << 19, 1 << 21),
        Some(_) if parallel::limit(workers) > 1 => 1 << 20,
        Some(_) => 1 << 17,
    };
    let block = (length + 1).clamp(1 << 16, most);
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
                // Batches have a certain number of records. The first one may still find
                // decimals in a column of numbers, those after it may not. A column with
                // nothing in the first one holds texts from then on.
                let left = |rec: usize| match plan {
                    Some(_) => BATCH - (rec - 1) % BATCH,
                    None => usize::MAX,
                };
                let settled = |kind: &Kind| !matches!(kind, Kind::Number | Kind::Blank);
                let pieces = if plan.is_some() && !kinds.iter().all(settled) {
                    cells::parse(bytes, &kinds, left(rec)).into_iter().collect()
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
                    let mut from = 0;
                    while from < piece.rows {
                        let to = piece.rows.min(from.saturating_add(left(rec)));
                        for ((_, col), cells) in cols.iter_mut().zip(&piece.columns) {
                            col.extend(cells, from..to)
                        }
                        rec += to - from;
                        from = to;
                        if plan.is_some() && (rec - 1).is_multiple_of(BATCH) {
                            consume(take_batch(&mut cols)?)?
                        }
                    }
                    size += piece.size
                }
                // The first batch ends in the middle of the text.
                if !(plan.is_some() && size > 0 && rec == BATCH + 1) {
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
                    let wanted = cols.len();
                    for (name, col) in &mut cols {
                        let item = fields.next().ok_or_else(|| {
                            uneven("missing", rec, row.split(',').count(), wanted)
                        })?;
                        col.push(item)
                            .map_err(|e| format!("CSV record {rec}, column '{name}': {e}"))?;
                    }
                    if fields.next().is_some() {
                        return Err(uneven("extra", rec, row.split(',').count(), wanted));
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
                // One too many is counted, to say how many there are.
                if let Some((name, col)) = cols.get_mut(count) {
                    col.push(s)
                        .map_err(|e| format!("CSV record {rec}, column '{name}': {e}"))?
                }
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
                // The strict reader takes such a mark away, which is right only at the start of
                // the file.
                if line.starts_with('\u{feff}') {
                    line.insert(0, '\u{feff}')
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
            let what = if count < cols.len() {
                "missing"
            } else {
                "extra"
            };
            return Err(uneven(what, rec, count, cols.len()));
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
        return Err("expected a CSV header, the file is empty".into());
    }
    if plan.is_none() || rec == 1 || !(rec - 1).is_multiple_of(BATCH) {
        consume(take_batch(&mut cols)?)?
    }
    Ok(())
}
fn uneven(what: &str, rec: usize, count: usize, wanted: usize) -> String {
    format!("{what} field at record {rec}: it has {count}, the header has {wanted}")
}
pub fn compare(a: &Value, b: &Value) -> R<std::cmp::Ordering> {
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
fn sort(c: &Buffer, thai: bool, down: bool, ids: &mut Vec<usize>) {
    const SIGN: u64 = 1 << 63;
    // Numbers without a sign that are in the same order. Zero has one place.
    let int = |x: i64| x as u64 ^ SIGN;
    let real = |x: f64| {
        let bits = (x + 0.).to_bits();
        if bits & SIGN == 0 { bits | SIGN } else { !bits }
    };
    let mut missing = vec![];
    let mut rows: Vec<(u64, usize)> = Vec::with_capacity(ids.len());
    // Texts in the order of a dictionary become numbers in the same order.
    let ranks = |texts: &[Str]| {
        let mut rank = vec![0; texts.len()];
        let places = thai::places(texts.iter().map(|s| s.as_str()));
        for pair in places.windows(2) {
            rank[pair[1].1] = rank[pair[0].1] + u64::from(pair[0].0 != pair[1].0)
        }
        rank
    };
    match c {
        Buffer::Int(v) => rows.extend(ids.iter().map(|&i| (int(v[i]), i))),
        Buffer::MaybeInt(v) => {
            for &i in ids.iter() {
                match v[i] {
                    NO_INT => missing.push(i),
                    x => rows.push((int(x), i)),
                }
            }
        }
        Buffer::Bool(v) => rows.extend(ids.iter().map(|&i| (u64::from(v[i]), i))),
        // What stands for a missing one is not a number either.
        Buffer::Real(v) | Buffer::MaybeReal(v) => {
            for &i in ids.iter() {
                if v[i].is_nan() {
                    missing.push(i)
                } else {
                    rows.push((real(v[i]), i))
                }
            }
        }
        Buffer::Categories(keys, dict) | Buffer::MaybeCategories(keys, dict) => {
            let rank = if thai {
                ranks(dict)
            } else {
                let mut sorted: Vec<_> = (0..dict.len()).collect();
                sorted.sort_by(|&a, &b| dict[a].cmp(&dict[b]));
                let mut rank = vec![0; dict.len()];
                for pair in sorted.windows(2) {
                    // The same text can be in a dictionary twice.
                    rank[pair[1]] = rank[pair[0]] + u64::from(dict[pair[0]] != dict[pair[1]])
                }
                rank
            };
            for &i in ids.iter() {
                match rank.get(keys[i] as usize) {
                    Some(rank) => rows.push((*rank, i)),
                    None => missing.push(i),
                }
            }
        }
        Buffer::Mixed(v) if thai && ids.iter().any(|&i| matches!(v[i], Text(_))) => {
            let mut there = vec![];
            for &i in ids.iter() {
                match &v[i] {
                    Text(s) => there.push((i, s.clone())),
                    _ => missing.push(i),
                }
            }
            let (places, texts): (Vec<_>, Vec<_>) = there.into_iter().unzip();
            rows.extend(ranks(&texts).into_iter().zip(places))
        }
        Buffer::Mixed(v) => {
            let whole = ids.iter().all(|&i| matches!(v[i], Int(_) | Value::Missing));
            let mut exact = false;
            let mut other = vec![];
            for &i in ids.iter() {
                match &v[i] {
                    Value::Missing => missing.push(i),
                    Int(x) if whole => rows.push((int(*x), i)),
                    Int(x) => {
                        exact |= x.unsigned_abs() > (1 << 53);
                        rows.push((real(*x as f64), i))
                    }
                    x => match x.num() {
                        Ok(x) if x.is_nan() => missing.push(i),
                        Ok(x) => rows.push((real(x), i)),
                        Err(_) => other.push(i),
                    },
                }
            }
            // An integer may round to its neighbour's key in a mixed column.
            // Refine only ties, leaving equal values stable and missing rows last.
            if exact {
                rows.sort_by(|&(a, i), &(b, j)| {
                    let order = a.cmp(&b).then_with(|| match (&v[i], &v[j]) {
                        (Int(x), Int(y)) => x.cmp(y),
                        (Int(x), y) => math::whole_and_real(*x, y.num().unwrap()),
                        (x, Int(y)) => math::whole_and_real(*y, x.num().unwrap()).reverse(),
                        _ => std::cmp::Ordering::Equal,
                    });
                    if down { order.reverse() } else { order }
                });
                ids.clear();
                ids.extend(rows.into_iter().map(|(_, i)| i));
                ids.extend(missing);
                return;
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

// A missing value is neither equal to, unlike, above nor below anything, so its row is left out.
fn filter(df: &Frame, key: &str, op: &str, rhs: &Value, workers: usize) -> R<RowMap> {
    matching(df.col(key)?, key, op, rhs, &Rows::of(df), workers)
}
/// Those of the rows in which a column compares like this with a value.
pub fn matching(
    c: &Buffer,
    key: &str,
    op: &str,
    rhs: &Value,
    rows: &Rows,
    workers: usize,
) -> R<RowMap> {
    if matches!(rhs, Value::Missing) {
        return Err(format!(
            "nothing equals a missing value, use drop_na({key}) or is_na"
        ));
    }
    // Less, the same, greater.
    let wanted = match op {
        "<" => [true, false, false],
        "<=" => [true, true, false],
        "==" => [false, true, false],
        ">=" => [false, true, true],
        ">" => [false, false, true],
        "!=" => [true, false, true],
        _ => return Err("invalid comparison".into()),
    };
    if let Some(found) = columns::filter(c, rows, wanted, rhs, workers) {
        return Ok(found);
    }
    let mut found = vec![];
    for i in rows.iter() {
        let x = c.get(i).unwrap();
        if !matches!(x, Value::Missing) && wanted[(compare(&x, rhs)? as i8 + 1) as usize] {
            found.push(i)
        }
    }
    Ok(RowMap::Ids(found))
}
fn summarize(df: &Frame, specs: &Buffer, workers: usize) -> R<Value> {
    let mut reduction = Reduction::default();
    reduction.append(df, specs, workers)?;
    frame(reduction.finish()?)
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
    batches(&plan.path, Some(plan), None, workers, |mut batch| {
        for ((op, args), index) in plan.steps.iter().zip(&indexes) {
            if let Some(index) = index {
                let Value::Frame(df) = batch else {
                    return Err("join expects DataFrame".into());
                };
                batch = index.apply(op, &df, 1)?;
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
    frame(reduction.finish()?)
}
pub fn call(name: &str, args: &[Value], workers: usize) -> R<Value> {
    use Value::Frame as Table;
    let invalid = || format!("invalid arguments to {name}");
    match (name, args) {
        ("scan_csv", [Text(path)]) => {
            allow::read(path)?;
            return Ok(Value::Scan(Rc::new(Scan {
                path: path.clone(),
                schema: Fields::new(),
                steps: vec![],
            })));
        }
        ("scan_csv_as", [Text(path), Value::Dict(schema)]) => {
            allow::read(path)?;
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
            return JoinIndex::new(params)?.apply(name, df, workers);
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
        ("write_csv", [Table(df), Text(path)]) => return export(df, path, workers),
        ("overwrite_csv", [Table(df), Text(path)]) => {
            allow::write(path)?;
            replace_file(path, |file| cells::write(df, file, workers))?;
            return Ok(Value::Unit);
        }
        ("mutate", [Table(df), Text(alias), Text(col), Text(op), rhs]) => {
            return mutate(df, alias, col, op, rhs, workers);
        }
        ("mutate", [Table(df), Text(alias), Array(f)]) => {
            fresh(df, alias)?;
            let new = formula::column(df, alias, f, workers)?;
            return Ok(with_column(df, alias, new));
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
            if let Some(present) = columns::present(col, &Rows::of(df), workers)
                && present.len() != df.len()
            {
                result.rows = Some(Rc::new(present))
            }
        }
        ("fill_na", [Text(k), replacement]) => {
            if let Some(filled) = fill(df.col(k)?, replacement, workers) {
                result.columns.iter_mut().find(|c| c.0 == **k).unwrap().1 = Rc::new(filled)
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
        ("filter", [Array(f)]) => {
            let selected = formula::filter(df, f, workers)?;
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
            let mut thai = false;
            let mut add = |item: &Value| {
                let (name, down) = match item {
                    // No column, but the order of the texts.
                    Array(two) if two.len() == 2 => {
                        thai = thai::wanted(text(&two.get(1).unwrap())?)?;
                        return Ok(());
                    }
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
                sort(col, thai, *down, &mut ids)
            }
            result.rows = Some(Rc::new(RowMap::Ids(ids)))
        }
        _ => return Err(invalid()),
    }
    Ok(Table(Rc::new(result)))
}

/// A column with another value for each missing one. Gives nothing if it has no room for
/// missing ones.
fn fill(c: &Buffer, replacement: &Value, workers: usize) -> Option<Buffer> {
    /// One decimal makes all of the column decimals, also in a part of a file where nothing
    /// is missing.
    fn any(c: &Buffer) -> bool {
        match c {
            Buffer::MaybeReal(v) => v.iter().any(|x| !no_real(*x)),
            Buffer::Mixed(v) => v.iter().any(|x| matches!(x, F64(_))),
            _ => false,
        }
    }
    let decimal = matches!(replacement, F64(_) | Value::F32(_)) || any(c);
    let n = c.len();
    match (c, replacement) {
        (Buffer::Int(_) | Buffer::Real(_) | Buffer::Categories(..) | Buffer::Bool(_), _) => {
            return None;
        }
        (Buffer::MaybeInt(v), Int(new)) => {
            let filled = |i: usize| Some(if v[i] == NO_INT { *new } else { v[i] });
            return column(n, workers, filled).map(Buffer::Int);
        }
        (Buffer::MaybeInt(v), F64(_) | Value::F32(_)) => {
            let new = replacement.num().unwrap();
            let filled = |i: usize| Some(if v[i] == NO_INT { new } else { v[i] as f64 });
            return column(n, workers, filled).map(Buffer::Real);
        }
        (Buffer::MaybeReal(v), Int(_) | F64(_) | Value::F32(_)) if decimal => {
            let new = replacement.num().unwrap();
            let filled = |i: usize| Some(if no_real(v[i]) { new } else { v[i] });
            return column(n, workers, filled).map(Buffer::Real);
        }
        (Buffer::MaybeCategories(ids, dict), Text(new)) if dict.len() < NO_TEXT.into() => {
            let new_id = dict.len() as u16;
            let mut dict = dict.as_ref().clone();
            dict.push(new.clone());
            let filled = |id: &u16| if *id == NO_TEXT { new_id } else { *id };
            return Some(Buffer::Categories(
                ids.iter().map(filled).collect(),
                Rc::new(dict),
            ));
        }
        _ => (),
    }
    let widen = |v: Value| match v {
        Int(_) | Value::F32(_) if decimal => F64(v.num().unwrap()),
        _ => v,
    };
    let new = widen(replacement.clone());
    let filled = c.iter().map(|v| match v {
        Value::Missing => new.clone(),
        _ => widen(v),
    });
    Some(filled.collect::<Vec<_>>().into())
}
fn fresh(df: &Frame, alias: &str) -> R<()> {
    if alias.is_empty() {
        return Err("expected a name for the new column".into());
    }
    if df.group.iter().any(|key| key == alias) {
        return Err(format!(
            "cannot change '{alias}', the table is grouped by it"
        ));
    }
    Ok(())
}
fn with_column(df: &Frame, alias: &str, new: Rc<Buffer>) -> Value {
    let mut out = df.clone();
    match out.columns.iter_mut().find(|c| c.0 == alias) {
        Some(old) => old.1 = new,
        None => out.columns.push((alias.into(), new)),
    }
    Value::Frame(Rc::new(out))
}
fn mutate(df: &Frame, alias: &str, name: &str, op: &str, rhs: &Value, workers: usize) -> R<Value> {
    fresh(df, alias)?;
    if !matches!(op, "+" | "-" | "*" | "/" | "%") {
        return Err("invalid numeric operator".into());
    }
    let left = df.col(name)?.as_ref();
    let right = if let Text(k) = rhs {
        Ok(df.col(k)?.as_ref())
    } else {
        rhs.num()?;
        Err(rhs)
    };
    let new = calculate(left, right, op, &Rows::of(df), alias, workers)?;
    Ok(with_column(df, alias, Rc::new(new)))
}
/// `alias` is the name of the new column, or empty.
pub fn calculate(
    left: &Buffer,
    right: Result<&Buffer, &Value>,
    op: &str,
    rows: &Rows,
    alias: &str,
    workers: usize,
) -> R<Buffer> {
    let quick = || columns::compute(left, right, op.as_bytes()[0], rows, workers);
    // It always works on several hundred rows at once.
    match (rows.len() > 32).then(quick).flatten() {
        Some(result) => Ok(result),
        None => compute(left, right, op, rows).map_err(|(i, e)| match i {
            Some(i) if alias.is_empty() => format!("source index {i}: {e}"),
            Some(i) => format!("column '{alias}', source index {i}: {e}"),
            None => e,
        }),
    }
}
// Keep computed data aligned with the source columns. Excluded rows are never
// evaluated, so e.g. filtering out a zero divisor prevents a division error.
fn compute(
    left: &Buffer,
    right: Result<&Buffer, &Value>,
    op: &str,
    rows: &Rows,
) -> Result<Buffer, (Option<usize>, String)> {
    // A column of whole numbers stays one when some are missing. With a decimal
    // anywhere in it, all of it counts as decimals.
    let whole = |c: &Buffer| match c {
        Buffer::Int(_) | Buffer::MaybeInt(_) => true,
        Buffer::MaybeReal(v) => rows.iter().all(|i| no_real(v[i])),
        Buffer::Mixed(v) => rows.iter().all(|i| matches!(v[i], Int(_) | Value::Missing)),
        _ => false,
    };
    let widen = |x: Value, whole: bool| match x {
        Int(n) if !whole => F64(n as f64),
        x => x,
    };
    let (left_whole, right_whole) = (
        whole(left),
        right.map_or_else(|x| matches!(x, Int(_)), whole),
    );
    let ints = left_whole && right_whole;
    let mut result = if ints {
        Buffer::Int(vec![0; left.len()])
    } else {
        Buffer::Real(vec![0.; left.len()])
    };
    // Rows whose result is missing, because a value it needs is missing.
    let mut missing = vec![];
    for i in rows.iter() {
        let a = left.get(i).unwrap();
        let b = right.map_or_else(Value::clone, |c| c.get(i).unwrap());
        if matches!(a, Value::Missing) || matches!(b, Value::Missing) {
            missing.push(i);
            continue;
        }
        let one = || {
            a.num()?;
            b.num()?;
            Ok((widen(a, left_whole), widen(b, right_whole)))
        };
        let (a, b) = one().map_err(|e| (None, e))?;
        let x = a.binary(op, b).map_err(|e| (Some(i), e))?;
        match &mut result {
            Buffer::Int(v) => v[i] = x.int().map_err(|e| (None, e))?,
            Buffer::Real(v) => v[i] = x.num().map_err(|e| (None, e))?,
            _ => unreachable!(),
        }
    }
    if !missing.is_empty() {
        let mut values: Vec<_> = result.iter().collect();
        for i in missing {
            values[i] = Value::Missing
        }
        result = values.into()
    }
    Ok(result)
}

fn export(df: &Frame, path: &str, workers: usize) -> R<Value> {
    allow::write(path)?;
    let mut file =
        std::fs::File::create_new(path).map_err(|e| format!("{path}: {}", reason(&e)))?;
    if let Err(e) = cells::write(df, &mut file, workers) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(format!("{path}: {e}"));
    }
    Ok(Value::Unit)
}

/// The values in some rows. `gaps` says that some of them are no rows of the column, and then
/// its values are missing there.
fn gather(c: &Buffer, ids: &[usize], gaps: bool, workers: usize) -> Rc<Buffer> {
    fn some<T: Copy + Default + Send + Sync>(
        v: &[T],
        ids: &[usize],
        gap: T,
        workers: usize,
    ) -> Vec<T> {
        let value = |i: usize| Some(v.get(ids[i]).copied().unwrap_or(gap));
        column(ids.len(), workers, value).unwrap()
    }
    Rc::new(match c {
        Buffer::MaybeInt(v) => Buffer::MaybeInt(some(v, ids, NO_INT, workers)),
        Buffer::MaybeReal(v) => Buffer::MaybeReal(some(v, ids, NO_REAL, workers)),
        Buffer::MaybeCategories(v, dict) => {
            Buffer::MaybeCategories(some(v, ids, NO_TEXT, workers), dict.clone())
        }
        Buffer::Int(v) if !gaps => Buffer::Int(some(v, ids, 0, workers)),
        Buffer::Real(v) if !gaps => Buffer::Real(some(v, ids, 0., workers)),
        Buffer::Bool(v) if !gaps => Buffer::Bool(some(v, ids, false, workers)),
        Buffer::Categories(v, dict) if !gaps => {
            Buffer::Categories(some(v, ids, 0, workers), dict.clone())
        }
        Buffer::Int(v) if !v.contains(&NO_INT) => Buffer::MaybeInt(some(v, ids, NO_INT, workers)),
        Buffer::Real(v) if !v.iter().any(|x| no_real(*x)) => {
            Buffer::MaybeReal(some(v, ids, NO_REAL, workers))
        }
        Buffer::Categories(v, dict) => {
            Buffer::MaybeCategories(some(v, ids, NO_TEXT, workers), dict.clone())
        }
        c => {
            let value = |i: &usize| c.get(*i).unwrap_or(Value::Missing);
            Buffer::Mixed(ids.iter().map(value).collect())
        }
    })
}
fn converted(c: &Buffer, to: impl Fn(Value) -> Value) -> Buffer {
    let all = (0..c.len()).map(|i| to(c.get(i).unwrap()));
    all.collect::<Vec<_>>().into()
}
struct JoinIndex<'a> {
    right: &'a Frame,
    names: Vec<String>,
    matches: Matches,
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
        let matches = Matches::new(&Self::keys(right, &names)?, &Rows::of(right))?;
        Ok(Self {
            right,
            names,
            matches,
        })
    }
    fn keys<'b>(df: &'b Frame, names: &[String]) -> R<Vec<&'b Buffer>> {
        names.iter().map(|k| df.col(k).map(Rc::as_ref)).collect()
    }
    /// The keys of the left table, with numbers in the same form as on the right: 1 and 1.0 are
    /// the same key. Text and numbers never match, which is a mistake and not an empty result.
    fn alike<'b>(&self, left: &'b Frame) -> R<Vec<Cow<'b, Buffer>>> {
        let sort = |c: &Buffer, df: &Frame| {
            let first = Rows::of(df).iter().find(|i| !c.lacks(*i))?;
            Some(match c.get(first)? {
                Int(_) => "Int",
                F64(_) => "Float64",
                Text(_) => "String",
                Value::Bool(_) => "Bool",
                _ => return None,
            })
        };
        let mut all = vec![];
        for name in &self.names {
            let (a, b) = (left.col(name)?, self.right.col(name)?);
            all.push(match (sort(a, left), sort(b, self.right)) {
                (Some("Int"), Some("Float64")) => Cow::Owned(converted(a, |x| match x {
                    Int(x) if (x as f64) as i128 == x as i128 => F64(x as f64),
                    F64(x) => F64(x),
                    _ => Value::Missing,
                })),
                (Some("Float64"), Some("Int")) => Cow::Owned(converted(a, |x| match x {
                    F64(x) if x.fract() == 0. && x.abs() < 9e18 => Int(x as i64),
                    Int(x) => Int(x),
                    _ => Value::Missing,
                })),
                (Some(a), Some(b)) if a != b => {
                    return Err(format!(
                        "column '{name}' has {a} in the first table and {b} in the second"
                    ));
                }
                _ => Cow::Borrowed(a.as_ref()),
            })
        }
        Ok(all)
    }
    fn apply(&self, op: &str, left: &Frame, workers: usize) -> R<Value> {
        const NOWHERE: usize = usize::MAX;
        let rows = Rows::of(left);
        let keys = self.alike(left)?;
        let ids = self
            .matches
            .find(&keys.iter().map(Cow::as_ref).collect::<Vec<_>>(), &rows)?;
        if matches!(op, "semi_join" | "anti_join") {
            let found = |id: u32| !self.matches.rows(id).is_empty() == (op == "semi_join");
            let kept = rows.iter().zip(ids).filter(|(_, id)| found(*id));
            let mut result = left.clone();
            result.rows = Some(Rc::new(RowMap::Ids(kept.map(|(i, _)| i).collect())));
            return Ok(Value::Frame(Rc::new(result)));
        }
        // How many rows each row of the left table becomes.
        let all = op == "left_join";
        let becomes = |id: u32| self.matches.rows(id).len().max(usize::from(all));
        let single = self.matches.single();
        let mut count = 0usize;
        let mut same = left.rows.is_none();
        if single.is_some() {
            count = ids.iter().filter(|id| all || **id != NONE).count();
            same &= count == ids.len()
        } else {
            for id in &ids {
                let n = becomes(*id);
                same &= n == 1;
                count = count.checked_add(n).ok_or("join result too large")?
            }
        }
        let (mut lhs, mut rhs) = (vec![], vec![]);
        rhs.try_reserve_exact(count)
            .map_err(|_| "join result too large")?;
        if !same {
            lhs.try_reserve_exact(count)
                .map_err(|_| "join result too large")?
        }
        if let Some(places) = single {
            // One row or none for each, which is found without a jump that is hard to guess.
            let place = |id: u32| places.get(id as usize).copied().unwrap_or(NOWHERE);
            if count == ids.len() {
                rhs.extend(ids.iter().map(|id| place(*id)));
                if !same {
                    lhs.extend(rows.iter())
                }
            } else {
                rhs.resize(count, 0);
                lhs.resize(count, 0);
                let mut next = 0;
                for (i, id) in rows.iter().zip(&ids) {
                    if next == count {
                        break;
                    }
                    lhs[next] = i;
                    rhs[next] = place(*id);
                    next += usize::from(*id != NONE)
                }
            }
        } else {
            for id in &ids {
                match self.matches.rows(*id) {
                    [] if all => rhs.push(NOWHERE),
                    hits => rhs.extend_from_slice(hits),
                }
            }
            if !same {
                for (i, id) in rows.iter().zip(&ids) {
                    lhs.extend(std::iter::repeat_n(i, becomes(*id)))
                }
            }
        }
        let mut columns: Vec<_> = left
            .columns
            .iter()
            .map(|(k, c)| {
                let c = if same {
                    c.clone()
                } else {
                    gather(c, &lhs, false, workers)
                };
                (k.clone(), c)
            })
            .collect();
        // The sum of an empty column depends on what it could hold.
        let missing = all && (count == 0 || rhs.contains(&NOWHERE));
        for (name, col) in &self.right.columns {
            if self.names.contains(name) {
                continue;
            }
            let mut alias = name.clone();
            while columns.iter().any(|c| c.0 == alias) {
                alias.push_str("_right")
            }
            columns.push((alias, gather(col, &rhs, missing, workers)));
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
            // The strict reader takes one mark away at the start.
            let marked = format!("\u{feff}{line}");
            let strict: Vec<_> = data::records(marked.as_bytes()).unwrap().collect();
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
    // Whole columns at a time give the same as one row after the other.
    #[test]
    fn columns_match_single_rows() {
        use groups::tests::{Random, show};
        let mut r = Random(21);
        let list = |rows: &RowMap| (0..rows.len()).map(|i| rows.at(i)).collect::<Vec<_>>();
        let (mut quick, mut slow, mut wrong) = ([0; 2], 0, [0; 2]);
        for round in 0..20_000 {
            let rows = [0, 1, 3, 63, 64, 65, 130, 511, 512, 513, 1100][r.next(11)];
            let df = r.frame(2, rows);
            let (a, b) = (df.columns[0].1.as_ref(), df.columns[1].1.as_ref());
            let number = match r.next(7) {
                0 => Text(r.word()),
                1 => F64([r.real(), 0., f64::NAN][r.next(3)]),
                2 => Value::F32(0.1),
                3 => Value::Bool(true),
                4 => Int(0),
                // Often a value that is there.
                5 if rows > 0 => a.get(r.next(rows)).unwrap(),
                _ => Int(r.int(0)),
            };
            let (part, workers) = (Rows::of(&df), [1, 4][r.next(2)]);
            let op = ["<", "<=", "==", ">=", ">", "!="][r.next(6)];
            let result = filter(&df, "c0", op, &number, workers);
            let plain = || {
                let mut found = vec![];
                for i in part.iter() {
                    let x = a.get(i).unwrap();
                    if !matches!(x, Value::Missing) {
                        let order = compare(&x, &number)?;
                        let keep = match op {
                            "<" => order.is_lt(),
                            "<=" => order.is_le(),
                            "==" => order.is_eq(),
                            ">=" => order.is_ge(),
                            ">" => order.is_gt(),
                            _ => order.is_ne(),
                        };
                        if keep {
                            found.push(i)
                        }
                    }
                }
                Ok::<_, String>(found)
            };
            if !matches!(number, Value::Missing) {
                let right = plain();
                assert_eq!(
                    result.map(|x| list(&x)),
                    right,
                    "{round} {op} {}",
                    show(&number)
                );
                wrong[0] += usize::from(right.is_err())
            }
            let kept = part.iter().filter(|i| !a.lacks(*i));
            match columns::present(a, &part, workers) {
                Some(found) => assert_eq!(list(&found), kept.collect::<Vec<_>>()),
                None => assert_eq!(kept.count(), part.len()),
            }
            let right = match r.next(2) {
                0 if !matches!(number, Text(_) | Value::Missing) => Err(&number),
                _ => Ok(b),
            };
            let op = ["+", "-", "*", "/", "%"][r.next(5)];
            let found = columns::compute(a, right, op.as_bytes()[0], &part, workers);
            match (found, compute(a, right, op, &part)) {
                (Some(found), right) => {
                    let right = right.unwrap();
                    let all = |c: &Buffer| c.iter().map(|x| show(&x)).collect::<Vec<_>>();
                    assert_eq!(all(&found), all(&right), "{round} {op}");
                    // The sum of no rows is a whole number for one kind only.
                    let ints = [&found, &right].map(|c| matches!(c, Buffer::Int(_)));
                    assert_eq!(ints[0], ints[1], "{round} {op}");
                    quick[usize::from(found.iter().any(|x| x == Value::Missing))] += 1
                }
                (None, Ok(_)) => slow += 1,
                (None, Err(_)) => wrong[1] += 1,
            }
        }
        assert!(
            quick[0] > 3000 && quick[1] > 300 && slow < 2500,
            "{quick:?} {slow}"
        );
        assert!(wrong[0] > 2000 && wrong[1] > 2000, "{wrong:?}")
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
                                Buffer::Bool(_) => "bool",
                                Buffer::MaybeInt(_) => "whole?",
                                Buffer::MaybeReal(_) => "real?",
                                Buffer::MaybeCategories(..) => "texts?",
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
