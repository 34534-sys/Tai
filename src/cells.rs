// Reads many complete CSV records at once, column by column. The parts of a large block
// of text go to several cores. Whatever is unusual in a part gives nothing at all, and the
// reader in frame.rs then goes through the same text record by record, which finds the
// same values or says what is wrong and where. Writes them on several cores too.
use super::*;
use columns::{Item, Shared};
use groups::Rows;
use std::{borrow::Cow, io};

/// What a column holds.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Skip,
    /// Whole numbers, or decimals from the first one on.
    Number,
    Int,
    Real,
    Text,
    MaybeInt,
    MaybeReal,
    MaybeText,
}
/// The values of one column in some records.
#[derive(Debug, PartialEq)]
pub enum Cells<'a> {
    Skip,
    Ints(Vec<i64>),
    Reals(Vec<f64>),
    /// With `NO_INT` or `NO_REAL` for each missing one.
    MaybeInts(Vec<i64>),
    MaybeReals(Vec<f64>),
    Texts(Texts<'a>),
}
#[derive(Debug, PartialEq)]
pub struct Piece<'a> {
    pub columns: Vec<Cells<'a>>,
    pub rows: usize,
    /// How many bytes these records take.
    pub size: usize,
    /// Whether a zero with a minus sign became a whole number, which has no such zero.
    pub minus: bool,
}

/// Texts that are often the same.
#[derive(Default)]
pub struct Texts<'a> {
    /// For every row the number of its text, or `NO_TEXT`.
    pub ids: Vec<u16>,
    pub different: Vec<Cow<'a, str>>,
    /// The text of every row instead, when there are too many different ones.
    pub all: Vec<Option<Cow<'a, str>>>,
    places: Places,
    seed: u64,
}
impl PartialEq for Texts<'_> {
    fn eq(&self, other: &Self) -> bool {
        (&self.ids, &self.different, &self.all) == (&other.ids, &other.different, &other.all)
    }
}
impl std::fmt::Debug for Texts<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:?} {:?} {:?}", self.ids, self.different, self.all)
    }
}
impl<'a> Texts<'a> {
    /// So many different texts are put together, if they are not longer than that.
    pub const MOST: usize = if cfg!(test) { 60 } else { 4096 };
    pub const LONGEST: usize = 128;
    fn push(&mut self, s: Option<Cow<'a, str>>) {
        if !self.all.is_empty() {
            return self.all.push(s);
        }
        let Some(s) = s else {
            return self.ids.push(NO_TEXT);
        };
        let hash = short::hash(&s, self.seed);
        let known = |i: usize| short::same(self.different[i].as_bytes(), s.as_bytes());
        match self.places.find(hash, known) {
            Ok(i) => self.ids.push(i as u16),
            Err(at) if self.different.len() < Self::MOST && s.len() <= Self::LONGEST => {
                self.places.add(at, hash);
                self.ids.push(self.different.len() as u16);
                self.different.push(s)
            }
            Err(_) => {
                let ids = std::mem::take(&mut self.ids);
                let text = |i: u16| self.different.get(i as usize).cloned();
                self.all = ids.into_iter().map(text).collect();
                self.all.push(Some(s))
            }
        }
    }
}

/// The powers of ten that a Float64 holds exactly.
const TENS: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
    1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];
/// Digits from there on, as a number, and where they end. Too many overflow quietly. The
/// text must end with something else.
#[inline(always)]
fn digits(bytes: &[u8], mut at: usize, mut n: u64) -> (u64, usize) {
    loop {
        let digit = bytes[at].wrapping_sub(b'0');
        if digit > 9 {
            return (n, at);
        }
        n = n.wrapping_mul(10).wrapping_add(u64::from(digit));
        at += 1
    }
}
/// A whole number in its usual form and where it ends.
#[inline(always)]
pub fn whole(bytes: &[u8], at: usize) -> Option<(i64, usize)> {
    let minus = bytes[at] == b'-';
    let start = at + usize::from(minus);
    let (n, end) = digits(bytes, start, 0);
    let count = end - start;
    if count == 0 || count > 18 {
        return None;
    }
    Some((if minus { -(n as i64) } else { n as i64 }, end))
}
/// A decimal number in its usual form and where it ends.
#[inline(always)]
pub fn decimal(bytes: &[u8], at: usize) -> Option<(f64, usize)> {
    let minus = bytes[at] == b'-';
    let start = at + usize::from(minus);
    let (mut n, mut end) = digits(bytes, start, 0);
    if end == start {
        return None;
    }
    let (mut count, mut scale) = (end - start, 0);
    if bytes[end] == b'.' {
        let point = end;
        (n, end) = digits(bytes, point + 1, n);
        scale = end - point - 1;
        count += scale;
        if scale == 0 {
            return None;
        }
    }
    // Both numbers are exact then, so dividing rounds once, to the nearest Float64.
    if count > 19 || n > 1 << 53 || scale >= TENS.len() {
        return None;
    }
    let x = n as f64 / TENS[scale];
    Some((if minus { -x } else { x }, end))
}
/// Where the next comma, quote or end of a line is. There must be one.
#[inline(always)]
fn delimiter(bytes: &[u8], mut at: usize) -> usize {
    const EACH: u64 = 0x0101_0101_0101_0101;
    while let Some(word) = bytes.get(at..at + 8) {
        let word = u64::from_le_bytes(word.try_into().unwrap());
        // The lowest bit that is set belongs to the first byte that is `c`.
        let find = |c: u8| {
            let other = word ^ (EACH * u64::from(c));
            other.wrapping_sub(EACH) & !other & (EACH << 7)
        };
        let hits = find(b',') | find(b'\n') | find(b'\r') | find(b'"');
        if hits != 0 {
            return at + hits.trailing_zeros() as usize / 8;
        }
        at += 8
    }
    while !matches!(bytes[at], b',' | b'\n' | b'\r' | b'"') {
        at += 1
    }
    at
}
/// The next field without its quotes, and where it ends.
pub fn field(text: &str, at: usize) -> Option<(Cow<'_, str>, usize)> {
    let bytes = text.as_bytes();
    if bytes[at] != b'"' {
        let end = delimiter(bytes, at);
        return Some((text[at..end].into(), end));
    }
    let start = at + 1;
    let (mut end, mut doubled) = (start, false);
    loop {
        end += bytes[end..].iter().position(|&b| b == b'"')?;
        if bytes.get(end + 1) != Some(&b'"') {
            break;
        }
        doubled = true;
        end += 2
    }
    let inner = &text[start..end];
    let inner = if doubled {
        inner.replace("\"\"", "\"").into()
    } else {
        inner.into()
    };
    Some((inner, end + 1))
}
// Preserve signs, whitespace, full i64 boundaries and the existing float promotion rules
// via the standard parser.
pub fn csv_int(s: &str) -> Option<i64> {
    s.trim().parse().ok()
}
pub fn real(s: &str) -> Option<f64> {
    s.trim().parse().ok().filter(|x: &f64| x.is_finite())
}
pub fn missing(s: &str) -> bool {
    s.is_empty() || s == "NA"
}

/// The records of a text up to some number of them, if all are as usual. It must end where
/// a record ends.
pub fn parse<'a>(bytes: &'a [u8], kinds: &[Kind], most: usize) -> Option<Piece<'a>> {
    let text = std::str::from_utf8(bytes).ok()?;
    if bytes.last() != Some(&b'\n') || kinds.is_empty() {
        return None;
    }
    // Records are about as long as the first one.
    let first = bytes.iter().position(|&b| b == b'\n').unwrap() + 1;
    let room = (bytes.len() / first + bytes.len() / first / 8 + 16).min(most);
    let mut columns: Vec<_> = kinds
        .iter()
        .map(|kind| match kind {
            Kind::Skip => Cells::Skip,
            Kind::Number | Kind::Int => Cells::Ints(Vec::with_capacity(room)),
            Kind::Real => Cells::Reals(Vec::with_capacity(room)),
            Kind::MaybeInt => Cells::MaybeInts(Vec::with_capacity(room)),
            Kind::MaybeReal => Cells::MaybeReals(Vec::with_capacity(room)),
            Kind::Text | Kind::MaybeText => Cells::Texts(Texts {
                ids: Vec::with_capacity(room),
                seed: seed(),
                ..Texts::default()
            }),
        })
        .collect();
    let (mut at, mut rows, mut minus) = (0, 0, false);
    while at < bytes.len() && rows < most {
        let last = columns.len() - 1;
        for (i, column) in columns.iter_mut().enumerate() {
            let start = at;
            at = match column {
                Cells::Ints(v) => match whole(bytes, at) {
                    Some((x, end)) if matches!(bytes[end], b',' | b'\n' | b'\r') => {
                        minus |= x == 0 && bytes[start] == b'-';
                        v.push(x);
                        end
                    }
                    _ => {
                        let (s, end) = field(text, at)?;
                        if let Some(x) = csv_int(&s) {
                            minus |= x == 0 && s.contains('-');
                            v.push(x)
                        } else {
                            if kinds[i] == Kind::Int {
                                return None;
                            }
                            let x = real(&s)?;
                            let mut all = Vec::with_capacity(v.capacity());
                            all.extend(v.iter().map(|x| *x as f64));
                            all.push(x);
                            *column = Cells::Reals(all)
                        }
                        end
                    }
                },
                Cells::Reals(v) => {
                    let (x, end) = decimal(bytes, at)
                        .filter(|(_, end)| matches!(bytes[*end], b',' | b'\n' | b'\r'))
                        .or_else(|| {
                            let (s, end) = field(text, at)?;
                            Some((real(&s)?, end))
                        })?;
                    v.push(x);
                    end
                }
                Cells::MaybeInts(v) => match whole(bytes, at) {
                    Some((x, end)) if matches!(bytes[end], b',' | b'\n' | b'\r') => {
                        v.push(x);
                        end
                    }
                    _ => {
                        let (s, end) = field(text, at)?;
                        v.push(if missing(&s) {
                            NO_INT
                        } else {
                            csv_int(&s).filter(|x| *x != NO_INT)?
                        });
                        end
                    }
                },
                Cells::MaybeReals(v) => match decimal(bytes, at) {
                    Some((x, end)) if matches!(bytes[end], b',' | b'\n' | b'\r') => {
                        v.push(x);
                        end
                    }
                    _ => {
                        let (s, end) = field(text, at)?;
                        v.push(if missing(&s) { NO_REAL } else { real(&s)? });
                        end
                    }
                },
                Cells::Texts(v) => {
                    let (s, end) = field(text, at)?;
                    let none = kinds[i] == Kind::MaybeText && missing(&s);
                    v.push((!none).then_some(s));
                    end
                }
                Cells::Skip => field(text, at)?.1,
            };
            match bytes.get(at)? {
                b',' if i < last => at += 1,
                b'\n' if i == last => at += 1,
                b'\r' if i == last && bytes[at + 1] == b'\n' => at += 2,
                _ => return None,
            }
        }
        rows += 1
    }
    Some(Piece {
        columns,
        rows,
        size: at,
        minus,
    })
}

/// How many quotes there are.
fn quotes(bytes: &[u8]) -> usize {
    // Few enough at a time for the sum to fit in a byte.
    let count = |part: &[u8]| part.iter().map(|&b| u8::from(b == b'"')).sum::<u8>();
    bytes.chunks(255).map(|part| usize::from(count(part))).sum()
}
/// Where the complete records at the start of a text end. The text must start with a record.
pub fn complete(bytes: &[u8]) -> usize {
    let mut open = !quotes(bytes).is_multiple_of(2);
    for (i, b) in bytes.iter().enumerate().rev() {
        match b {
            b'\n' if !open => return i + 1,
            b'"' => open = !open,
            _ => (),
        }
    }
    0
}
/// Reads complete records on several cores. Gives the pieces from the start on up to the
/// first one with something unusual.
pub fn pieces<'a>(bytes: &'a [u8], kinds: &[Kind], workers: usize) -> Vec<Piece<'a>> {
    const SMALL: usize = if cfg!(test) { 64 } else { 1 << 17 };
    let count = parallel::limit(workers).min(bytes.len() / SMALL + 1);
    let mut parts = vec![];
    let mut rest = bytes;
    for left in (1..=count).rev() {
        // Cut after the first line that ends outside of quotes.
        let mut at = rest.len() / left;
        let mut open = !quotes(&rest[..at]).is_multiple_of(2);
        while at < rest.len() {
            at += 1;
            match rest[at - 1] {
                b'\n' if !open => break,
                b'"' => open = !open,
                _ => (),
            }
        }
        let part;
        (part, rest) = rest.split_at(at);
        if !part.is_empty() {
            parts.push((part, None))
        }
    }
    if let [(part, done)] = &mut parts[..] {
        *done = parse(part, kinds, usize::MAX)
    } else {
        parallel::jobs(parts.iter_mut().collect(), |(part, done)| {
            *done = parse(part, kinds, usize::MAX)
        })
    }
    parts.into_iter().map_while(|(_, done)| done).collect()
}

/// The values of a column that become fields.
enum Source<'a> {
    Ints(&'a [i64]),
    MaybeInts(&'a [i64]),
    Reals(&'a [f64]),
    Bools(&'a [bool]),
    /// With the field for each of the different ones. All others are missing.
    Texts(&'a [u16], Vec<Cow<'a, str>>),
    Mixed(&'a [Shared]),
}
impl<'a> Source<'a> {
    fn new(c: &'a Buffer) -> Self {
        match c {
            Buffer::Int(v) => Self::Ints(v),
            Buffer::MaybeInt(v) => Self::MaybeInts(v),
            Buffer::Real(v) | Buffer::MaybeReal(v) => Self::Reals(v),
            Buffer::Bool(v) => Self::Bools(v),
            Buffer::Categories(ids, dict) | Buffer::MaybeCategories(ids, dict) => {
                Self::Texts(ids, dict.iter().map(|s| data::csv_field(s)).collect())
            }
            Buffer::Mixed(v) => Self::Mixed(Shared::all(v)),
        }
    }
    /// Adds the field of a row. Gives false for something that has none.
    #[inline(always)]
    fn write(&self, i: usize, out: &mut Vec<u8>) -> bool {
        let int = |out: &mut Vec<u8>, x| out.extend_from_slice(Digits::new(x).as_str().as_bytes());
        let real = |out: &mut Vec<u8>, x: f64| {
            if let Some(x) = Decimal::new(x, true) {
                out.extend_from_slice(x.as_str().as_bytes())
            } else if x.is_finite() {
                out.extend_from_slice(format!("{x:?}").as_bytes())
            }
            x.is_finite()
        };
        let bool = |out: &mut Vec<u8>, x: bool| {
            out.extend_from_slice(if x { b"true" } else { b"false" });
        };
        match self {
            Self::Ints(v) => int(out, v[i]),
            Self::MaybeInts(v) if v[i] == NO_INT => (),
            Self::MaybeInts(v) => int(out, v[i]),
            Self::Reals(v) => return no_real(v[i]) || real(out, v[i]),
            Self::Bools(v) => bool(out, v[i]),
            Self::Texts(ids, fields) => {
                if let Some(s) = fields.get(usize::from(ids[i])) {
                    out.extend_from_slice(s.as_bytes())
                }
            }
            Self::Mixed(v) => match v[i].get() {
                Item::Missing => (),
                Item::Int(x) => int(out, x),
                Item::Real(x) => return real(out, x),
                Item::Single(x) if x.is_finite() => {
                    out.extend_from_slice(format!("{x:?}").as_bytes())
                }
                Item::Text(s) => out.extend_from_slice(data::csv_field(s).as_bytes()),
                Item::Bool(x) => bool(out, x),
                Item::Single(_) | Item::Other => return false,
            },
        }
        true
    }
}
/// Writes a table with its header. Several cores make the text of some rows each, and then it
/// goes out in the order of the rows.
pub fn write(df: &Frame, out: &mut impl io::Write, workers: usize) -> io::Result<()> {
    const PART: usize = if cfg!(test) { 20 } else { 8192 };
    let names: Vec<_> = df.columns.iter().map(|(k, _)| data::csv_field(k)).collect();
    let header = names.join(",") + "\r\n";
    let columns: Vec<_> = df.columns.iter().map(|(_, c)| Source::new(c)).collect();
    let rows = Rows::of(df);
    let mut parts = rows.parts(PART);
    let mut texts = vec![(header.into_bytes(), true)];
    loop {
        for (text, fine) in &mut texts {
            out.write_all(text)?;
            if !*fine {
                return Err(io::Error::other("CSV requires finite scalar values"));
            }
            text.clear()
        }
        // Cores differ in speed, so there is more than one part for each.
        let some: Vec<_> = parts.by_ref().take(2 * parallel::limit(workers)).collect();
        texts.resize_with(some.len(), || (vec![], true));
        let mut work: Vec<_> = some.into_iter().zip(&mut texts).collect();
        let make = |(rows, (text, fine)): (Rows, &mut (Vec<u8>, bool))| {
            for i in rows.iter() {
                for (at, c) in columns.iter().enumerate() {
                    if at > 0 {
                        text.push(b',')
                    }
                    if !c.write(i, text) {
                        return *fine = false;
                    }
                }
                text.extend_from_slice(b"\r\n")
            }
        };
        match work.len() {
            0 => return Ok(()),
            1 => make(work.pop().unwrap()),
            _ => parallel::jobs(work, make),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    // The parts of several cores make the same text as one row after the other.
    #[test]
    fn files_match_single_rows() {
        let mut r = groups::tests::Random(31);
        let (mut fine, mut wrong) = (0, 0);
        for round in 0..6000 {
            let rows = [0, 1, 19, 20, 21, 40, 130][r.next(7)];
            let columns = 1 + r.next(4);
            let mut df = r.frame(columns, rows);
            if round % 3 == 0 {
                df.columns[0].0 = "a \"name\", with".into()
            }
            let line = |fields: Vec<String>| {
                let fields: Vec<_> = fields.iter().map(|s| data::csv_field(s)).collect();
                fields.join(",") + "\r\n"
            };
            let plain = || {
                let mut out = line(df.columns.iter().map(|(k, _)| k.clone()).collect());
                for i in df.indices() {
                    let field = |(_, c): &(String, Rc<Buffer>)| match c.get(i).unwrap() {
                        Value::Missing => Some(String::new()),
                        Value::F64(x) if x.is_finite() => Some(format!("{x:?}")),
                        Value::F32(x) if x.is_finite() => Some(format!("{x:?}")),
                        x @ (Value::Int(_) | Value::Bool(_) | Value::String(_)) => Some(x.show()),
                        _ => None,
                    };
                    out += &line(df.columns.iter().map(field).collect::<Option<_>>()?)
                }
                Some(out)
            };
            let mut out = vec![];
            let done = write(&df, &mut out, 1 + r.next(4));
            match plain() {
                Some(plain) => {
                    done.unwrap();
                    assert_eq!(String::from_utf8(out).unwrap(), plain);
                    fine += 1
                }
                None => {
                    let e = done.unwrap_err().to_string();
                    assert_eq!(e, "CSV requires finite scalar values");
                    wrong += 1
                }
            }
        }
        assert!(fine > 3000 && wrong > 80, "{fine} {wrong}")
    }
}
