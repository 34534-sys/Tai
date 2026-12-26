use super::*;
use Value::{Array, Bool, Dict, F64, Int, String as Text, Struct, Unit};
use std::{
    borrow::Cow,
    io::{BufRead, Write as _},
};

pub fn signature(n: &str) -> Option<(&'static [&'static str], &'static str)> {
    Some(match n {
        "assert" => (&["Bool"], "Unit"),
        "assert_eq" => (&["", ""], "Unit"),
        "read_async" => (&["String"], "ReadTask"),
        "await_text" => (&["ReadTask"], "String"),
        "app_data_dir" => (&["String"], "String"),
        "args" => (&[], "Array<String>"),
        "read_text" | "trim" | "upper" | "lower" => (&["String"], "String"),
        "write_text" => (&["String", "String"], "Unit"),
        "split" => (&["String", "String"], "Array<String>"),
        "join" => (&["Array", "String"], "String"),
        "contains" => (&["", ""], "Bool"),
        "parse_int" => (&["String"], "Int"),
        "parse_float" => (&["String"], "Float64"),
        "str" | "json_encode" => (&[""], "String"),
        "json_response" | "text_response" => (&["Int", ""], "Dict"),
        "json_decode" => (&["String"], ""),
        "csv_decode" => (&["String"], "Array<Array>"),
        "csv_encode" => (&["Array"], "String"),
        "attempt" => (&[""], "Dict"),
        "fail" => (&["String"], ""),
        _ => return None,
    })
}
fn text(s: impl Into<Str>) -> Value {
    Text(s.into())
}
fn array(v: Vec<Value>) -> Value {
    Array(Rc::new(v.into()))
}
pub fn result(r: R<Value>) -> Value {
    thread_local! {
        /// The names in their order, and the reason when there is none.
        static KNOWN: ([Rc<str>; 3], Value) = (["error", "ok", "value"].map(Rc::from), text(""));
    }
    let ([error, ok, value], none) = KNOWN.with(Clone::clone);
    let (works, x, reason) = match r {
        Ok(x) => (true, x, none),
        Err(e) => (false, Unit, text(e)),
    };
    dict(Fields::ordered(vec![
        (error, reason),
        (ok, Bool(works)),
        (value, x),
    ]))
}
// Pick the per-user data folder for the running OS from the environment values.
/// The folder of an application, which may not be there yet.
pub fn app_folder(name: &str) -> R<std::path::PathBuf> {
    let odd = name.trim().is_empty() || name.contains(['/', '\\', '\0']);
    if odd || matches!(name, "." | "..") {
        return Err("expected an application name".into());
    }
    let of = std::env::var_os;
    data_dir(name, of("HOME"), of("XDG_DATA_HOME"), of("APPDATA"))
}
fn data_dir(
    name: &str,
    home: Option<std::ffi::OsString>,
    xdg: Option<std::ffi::OsString>,
    appdata: Option<std::ffi::OsString>,
) -> R<std::path::PathBuf> {
    use std::path::PathBuf;
    let mut path = if cfg!(windows) {
        let base = PathBuf::from(appdata.ok_or("APPDATA is unavailable")?);
        if !base.is_absolute() {
            return Err("APPDATA is unavailable".into());
        }
        base
    } else if let Some(base) = xdg
        .map(PathBuf::from)
        .filter(|p| !cfg!(target_os = "macos") && p.is_absolute())
    {
        base
    } else {
        let mut base = PathBuf::from(home.ok_or("HOME is unavailable")?);
        if !base.is_absolute() {
            return Err("expected absolute HOME".into());
        }
        base.push(if cfg!(target_os = "macos") {
            "Library/Application Support"
        } else {
            ".local/share"
        });
        base
    };
    path.push(name);
    Ok(path)
}
/// The function itself, for a place that calls it often.
pub(super) fn direct(n: &str) -> Option<Direct> {
    Some(match n {
        "assert" => assert,
        "assert_eq" => assert_eq,
        "str" => str,
        "parse_int" => parse_int,
        "parse_float" => parse_float,
        "trim" => trim,
        "upper" => upper,
        "lower" => lower,
        "contains" => contains,
        "split" => split,
        "join" => join,
        "json_encode" => json_encode,
        "json_decode" => json_decode,
        _ => return None,
    })
}
#[cold]
fn misused(n: &str) -> R<Value> {
    Err(format!("invalid arguments to {n}"))
}
pub fn assert(v: &[Value]) -> R<Value> {
    match v {
        [Bool(true)] => Ok(Unit),
        [Bool(false)] => Err("assertion failed".into()),
        _ => misused("assert"),
    }
}
pub fn assert_eq(v: &[Value]) -> R<Value> {
    match v {
        [a, b] if a == b => Ok(Unit),
        [a, b] => Err(format!(
            "assertion failed: {} ({}) != {} ({})",
            a.show(),
            a.ty(),
            b.show(),
            b.ty()
        )),
        _ => misused("assert_eq"),
    }
}
pub fn str(v: &[Value]) -> R<Value> {
    match v {
        [Text(s)] => Ok(Text(s.clone())),
        [Int(x)] => Ok(Text(Str::number(*x))),
        [x] => Ok(Text(Str::show(x))),
        _ => misused("str"),
    }
}
pub fn parse_int(v: &[Value]) -> R<Value> {
    match v {
        [Text(s)] => s.trim().parse().map(Int).map_err(|_| "invalid Int".into()),
        _ => misused("parse_int"),
    }
}
pub fn parse_float(v: &[Value]) -> R<Value> {
    match v {
        [Text(s)] => finite(s.trim()),
        _ => misused("parse_float"),
    }
}
pub fn trim(v: &[Value]) -> R<Value> {
    let [Text(s)] = v else {
        return misused("trim");
    };
    let part = s.trim();
    Ok(Text(if part.len() == s.len() {
        s.clone()
    } else {
        part.into()
    }))
}
pub fn upper(v: &[Value]) -> R<Value> {
    match v {
        [Text(s)] => Ok(Text(s.upper())),
        _ => misused("upper"),
    }
}
pub fn lower(v: &[Value]) -> R<Value> {
    match v {
        [Text(s)] => Ok(Text(s.lower())),
        _ => misused("lower"),
    }
}
pub fn contains(v: &[Value]) -> R<Value> {
    match v {
        [Text(s), Text(p)] => Ok(Bool(p.is_empty() || short::find(s, p).is_some())),
        [Array(all), x] => Ok(Bool(match (all.as_ref(), x) {
            (Buffer::Int(all), Int(x)) => all.contains(x),
            (all, x) => all.iter().any(|item| item == *x),
        })),
        _ => misused("contains"),
    }
}
pub fn split(v: &[Value]) -> R<Value> {
    let [Text(s), Text(p)] = v else {
        return misused("split");
    };
    if p.is_empty() {
        return Ok(array(
            s.char_indices()
                .map(|(i, c)| text(&s[i..i + c.len_utf8()]))
                .collect(),
        ));
    }
    let mut count = 1;
    short::places(s, p, |_| count += 1);
    let (mut parts, mut from) = (Vec::with_capacity(count), 0);
    short::places(s, p, |at| {
        parts.push(text(&s[from..at]));
        from = at + p.len()
    });
    parts.push(text(&s[from..]));
    Ok(Array(Rc::new(Buffer::Mixed(parts))))
}
pub fn join(v: &[Value]) -> R<Value> {
    let [Array(xs), Text(p)] = v else {
        return misused("join");
    };
    let all: Cow<[Value]> = match xs.as_ref() {
        Buffer::Mixed(v) => v.as_slice().into(),
        xs => xs.iter().collect(),
    };
    fn text(x: &Value) -> Option<&str> {
        match x {
            Text(s) => Some(s),
            _ => None,
        }
    }
    let mut size = 0;
    for x in all.iter() {
        size += text(x).ok_or("join expects strings")?.len() + p.len()
    }
    let mut between = "";
    let parts = all.iter().filter_map(text);
    let parts = parts.flat_map(|s| [std::mem::replace(&mut between, p), s]);
    Ok(Text(Str::gather(size, parts)))
}
pub fn json_encode(v: &[Value]) -> R<Value> {
    let [x] = v else {
        return misused("json_encode");
    };
    let mut out = String::new();
    encode(x, &mut out, 0)?;
    Ok(text(out))
}
pub fn json_decode(v: &[Value]) -> R<Value> {
    match v {
        [Text(s)] => decode(s),
        _ => misused("json_decode"),
    }
}
pub fn call(n: &str, v: &[Value], args: &[String]) -> R<Value> {
    if let Some(f) = direct(n) {
        return f(v);
    }
    match (n, v) {
        ("json_response" | "text_response", [Int(status), body]) => {
            if !(200..=599).contains(status) {
                return Err("HTTP status must be 200..599".into());
            }
            let json = n == "json_response";
            let content = if json {
                let mut s = String::new();
                encode(body, &mut s, 0)?;
                text(s)
            } else {
                body.check("String")?;
                body.clone()
            };
            Ok(dict(Fields::from([
                ("status".into(), Int(*status)),
                ("body".into(), content),
                ("json".into(), Bool(json)),
            ])))
        }
        ("read_async", [Text(path)]) => Ok(Value::Task(Rc::new(parallel::ReadTask::start(path)?))),
        ("await_text", [Value::Task(job)]) => job.wait().map(text),
        ("app_data_dir", [Text(name)]) => {
            app_folder(name)?;
            allow::app_data(name)?;
            let path = app_folder(name)?;
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            allow::now_own(&path)?;
            Ok(text(path.to_str().ok_or("invalid application path")?))
        }
        ("args", []) => Ok(array(args.iter().cloned().map(text).collect())),
        ("read_text", [Text(path)]) => {
            allow::read(path)?;
            match Str::of_file(path) {
                Some(s) => Ok(Text(s)),
                // Not an ordinary file, or there is an error.
                None => std::fs::read_to_string(path.as_str())
                    .map(text)
                    .map_err(|e| format!("{path}: {}", reason(&e))),
            }
        }
        ("write_text", [Text(path), Text(body)]) => {
            allow::write(path)?;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path.as_str())
                .map_err(|e| format!("{path}: {}", reason(&e)))?;
            f.write_all(body.as_bytes())
                .map_err(|e| format!("{path}: {}", reason(&e)))?;
            Ok(Unit)
        }
        ("fail", [Text(msg)]) => Err(msg.to_string()),
        ("csv_decode", [Text(s)]) => csv(s),
        ("csv_encode", [Array(rows)]) => encode_csv(rows),
        _ => misused(n),
    }
}
fn finite(s: &str) -> R<Value> {
    s.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .map(F64)
        .ok_or_else(|| "expected finite Float64".into())
}
/// The fields of the first record and where it ends, if it is as usual. The text must end
/// with a line feed.
fn usual(all: &str, width: usize) -> Option<(Vec<Value>, usize)> {
    let bytes = all.as_bytes();
    let (mut fields, mut at) = (Vec::with_capacity(width), 0);
    loop {
        let (s, end) = bytes::field(all, at)?;
        fields.push(text(&*s));
        at = end + 1;
        match bytes[end] {
            b',' => (),
            b'\n' => return Some((fields, at)),
            b'\r' if bytes[at] == b'\n' => return Some((fields, at + 1)),
            _ => return None,
        }
    }
}
/// The next byte, which is still there afterwards.
fn peek(input: &mut impl BufRead) -> R<Option<u8>> {
    loop {
        match input.fill_buf() {
            Ok(bytes) => return Ok(bytes.first().copied()),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => (),
            Err(e) => return Err(e.to_string()),
        }
    }
}
/// The next record, byte by byte. Record delimiters inside quotes are data. UTF-8
/// conversion happens once per completed cell.
fn record(input: &mut impl BufRead) -> R<Value> {
    let mut fields = Vec::new();
    loop {
        let mut value = Vec::new();
        let mut quoted = peek(input)? == Some(b'"');
        if quoted {
            input.consume(1)
        }
        let mut closed = false;
        loop {
            let c = peek(input)?;
            input.consume(usize::from(c.is_some()));
            if quoted {
                match c {
                    Some(b'"') if peek(input) == Ok(Some(b'"')) => {
                        input.consume(1);
                        value.push(b'"')
                    }
                    Some(b'"') => {
                        quoted = false;
                        closed = true
                    }
                    Some(x) => value.push(x),
                    None => return Err("unclosed quote".into()),
                }
                continue;
            }
            match c {
                None | Some(b',' | b'\r' | b'\n') => {
                    fields.push(text(String::from_utf8(value).map_err(|_| "invalid UTF-8")?));
                    if c == Some(b',') {
                        break;
                    }
                    if c == Some(b'\r') && peek(input) == Ok(Some(b'\n')) {
                        input.consume(1)
                    }
                    return Ok(array(fields));
                }
                Some(b'"') => return Err("unexpected quote".into()),
                Some(_) if closed => return Err("unexpected character after quote".into()),
                Some(x) => value.push(x),
            }
        }
    }
}
/// The records of a text or a buffered file, which must keep its bytes until they are
/// consumed.
pub(super) fn records(mut input: impl BufRead) -> R<impl Iterator<Item = R<Value>>> {
    if input
        .fill_buf()
        .map_err(|e| e.to_string())?
        .starts_with(b"\xef\xbb\xbf")
    {
        input.consume(3)
    }
    // The next `lines` bytes are UTF-8 and end with a line feed.
    let (mut count, mut lines, mut width) = (0usize, 0, 0);
    Ok(std::iter::from_fn(move || {
        count += 1;
        let bytes = input.fill_buf().unwrap_or(&[]);
        if lines == 0 {
            let valid = match std::str::from_utf8(bytes) {
                Ok(s) => s.len(),
                Err(e) => e.valid_up_to(),
            };
            let end = bytes[..valid].iter().rposition(|&b| b == b'\n');
            lines = end.map_or(0, |i| i + 1)
        }
        if lines > 0 {
            // SAFETY: just checked, or before an earlier record.
            let all = unsafe { std::str::from_utf8_unchecked(&bytes[..lines]) };
            if let Some((fields, end)) = usual(all, width) {
                width = fields.len();
                lines -= end;
                input.consume(end);
                return Some(Ok(array(fields)));
            }
            lines = 0
        }
        if peek(&mut input) == Ok(None) {
            return None;
        }
        Some(record(&mut input).map_err(|e| format!("CSV record {count}: {e}")))
    }))
}
fn csv(s: &str) -> R<Value> {
    Ok(array(records(s.as_bytes())?.collect::<R<_>>()?))
}
/// The rows of a CSV file.
pub type Rows = Box<dyn Iterator<Item = R<Value>>>;
pub fn rows(path: Value) -> R<Rows> {
    let Text(path) = path else {
        return Err("csv_rows expects a path".into());
    };
    allow::read(&path)?;
    let file = std::fs::File::open(path.as_str()).map_err(|e| format!("{path}: {}", reason(&e)))?;
    let input = std::io::BufReader::with_capacity(1 << 16, file);
    Ok(Box::new(records(input)?))
}
/// A text as a field of CSV, in quotes if it needs them.
pub(super) fn csv_field(s: &str) -> Cow<'_, str> {
    let special = |b: &u8| matches!(b, b',' | b'"' | b'\n' | b'\r');
    if s.as_bytes().iter().any(special) || s.starts_with('\u{feff}') {
        format!("\"{}\"", s.replace('"', "\"\"")).into()
    } else {
        s.into()
    }
}
/// Goes through the values without copying those that are kept as such.
fn each(xs: &Buffer, mut f: impl FnMut(usize, &Value) -> R<()>) -> R<()> {
    match xs {
        Buffer::Mixed(v) => v.iter().enumerate().try_for_each(|(i, x)| f(i, x)),
        xs => xs.iter().enumerate().try_for_each(|(i, x)| f(i, &x)),
    }
}
fn encode_csv(rows: &Buffer) -> R<Value> {
    let mut out = String::new();
    for row in rows.iter() {
        let Array(fields) = row else {
            return Err("CSV expects rows of fields".into());
        };
        if fields.len() == 0 {
            return Err("CSV row has no fields".into());
        }
        each(&fields, |i, v| {
            if i != 0 {
                out.push(',')
            }
            match v {
                Text(s) => out.push_str(&csv_field(s)),
                Int(x) => out.push_str(Digits::new(*x).as_str()),
                Bool(_) | F64(_) | Value::F32(_) => out.push_str(&v.show()),
                _ => return Err("CSV expects scalar fields".into()),
            }
            Ok(())
        })?;
        out.push_str("\r\n")
    }
    Ok(text(out))
}
pub(super) fn quote(s: &str, out: &mut String) {
    use std::fmt::Write;
    out.push('"');
    let mut rest = s;
    loop {
        let end = short::special(rest.as_bytes());
        out.push_str(&rest[..end]);
        match rest.as_bytes().get(end) {
            None => break,
            Some(c @ (b'"' | b'\\')) => {
                out.push('\\');
                out.push(char::from(*c))
            }
            Some(c) => write!(out, "\\u{c:04x}").unwrap(),
        }
        rest = &rest[end + 1..]
    }
    out.push('"')
}
fn encode(v: &Value, out: &mut String, d: usize) -> R<()> {
    if d > 64 {
        return Err("JSON nesting exceeds 64".into());
    }
    match v {
        Text(s) => quote(s, out),
        Unit | Value::Missing => out.push_str("null"),
        Bool(x) => out.push_str(if *x { "true" } else { "false" }),
        Int(x) => out.push_str(Digits::new(*x).as_str()),
        F64(x) if x.is_finite() => match Decimal::new(*x, true) {
            Some(x) => out.push_str(x.as_str()),
            None => out.push_str(&format!("{x:?}")),
        },
        Value::F32(x) if x.is_finite() => out.push_str(&format!("{x:?}")),
        Array(xs) => {
            out.push('[');
            each(xs, |i, x| {
                if i != 0 {
                    out.push(',')
                }
                encode(x, out, d + 1)
            })?;
            out.push(']')
        }
        Struct(_) if v.is_case() => {
            return Err(format!(
                "JSON cannot encode {}, which is an enum. Make a Dict of it with match",
                v.ty()
            ));
        }
        Dict(_) | Struct(_) => {
            out.push('{');
            for (i, (k, x)) in v.parts().into_iter().flatten().enumerate() {
                if i != 0 {
                    out.push(',')
                }
                quote(k, out);
                out.push(':');
                encode(x, out, d + 1)?
            }
            out.push('}')
        }
        Value::Secret(_) => {
            return Err("JSON cannot encode a Secret, use reveal(...) to show it".into());
        }
        Value::Function(f) => return Err(format!("JSON cannot encode {}", called(&f.name))),
        _ => return Err("JSON cannot encode a task, matrix or non-finite number".into()),
    }
    Ok(())
}
struct Json<'a> {
    rest: &'a str,
    /// Whether the text ends with something that cannot be in a number.
    closed: bool,
    /// Names seen, because rows of data repeat the same ones. The number says how many names
    /// the last object had that began with this one.
    names: Vec<(Rc<str>, usize)>,
    places: Places,
    seed: u64,
    /// Which name probably comes next, because they mostly have the same order.
    next: usize,
}
fn decode(s: &str) -> R<Value> {
    let mut p = Json {
        rest: s,
        closed: !s.ends_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '.')),
        names: vec![],
        places: Places::default(),
        seed: seed(),
        next: 0,
    };
    let v = p
        .value(0)
        .map_err(|e| format!("JSON byte {}: {e}", s.len() - p.rest.len() + 1))?;
    p.space();
    if !p.rest.is_empty() {
        return Err("trailing JSON data".into());
    }
    Ok(v)
}
impl<'a> Json<'a> {
    fn first(&self) -> Option<u8> {
        self.rest.as_bytes().first().copied()
    }
    fn space(&mut self) {
        while let Some(b' ' | b'\n' | b'\r' | b'\t') = self.first() {
            self.rest = &self.rest[1..]
        }
    }
    /// Goes past an ASCII character if it comes next.
    fn take(&mut self, c: u8) -> bool {
        let found = self.first() == Some(c);
        if found {
            self.rest = &self.rest[1..]
        }
        found
    }
    fn next(&mut self) -> R<char> {
        let c = self.rest.chars().next().ok_or("unexpected end")?;
        self.rest = &self.rest[c.len_utf8()..];
        Ok(c)
    }
    fn hex(&mut self) -> R<u32> {
        let mut n = 0;
        for _ in 0..4 {
            n = n * 16 + self.next()?.to_digit(16).ok_or("bad Unicode escape")?
        }
        Ok(n)
    }
    fn string(&mut self) -> R<Cow<'a, str>> {
        if !self.take(b'"') {
            return Err("expected quoted string".into());
        }
        let mut out = String::new();
        loop {
            // Everything up to the next quote, backslash or control character.
            let (part, rest) = self.rest.split_at(short::special(self.rest.as_bytes()));
            self.rest = rest;
            if out.is_empty() && self.take(b'"') {
                return Ok(part.into());
            }
            out.push_str(part);
            match self.next()? {
                '"' => return Ok(out.into()),
                '\\' => out.push(match self.next()? {
                    c @ ('"' | '/' | '\\') => c,
                    'b' => '\x08',
                    'f' => '\x0c',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'u' => {
                        let mut n = self.hex()?;
                        if (0xd800..=0xdbff).contains(&n) {
                            if !self.take(b'\\') || !self.take(b'u') {
                                return Err("missing low surrogate".into());
                            }
                            let low = self.hex()?;
                            if !(0xdc00..=0xdfff).contains(&low) {
                                return Err("invalid low surrogate".into());
                            }
                            n = 0x10000 + (n - 0xd800) * 1024 + low - 0xdc00;
                        }
                        char::from_u32(n).ok_or("invalid Unicode scalar")?
                    }
                    _ => return Err("invalid escape".into()),
                }),
                _ => return Err("unescaped control character".into()),
            }
        }
    }
    /// Which of the names seen this one is. Only so many are remembered.
    fn known(&mut self, name: &str) -> Option<usize> {
        let right = |i: usize| match self.names.get(i) {
            Some((x, _)) => short::same(x.as_bytes(), name.as_bytes()),
            None => false,
        };
        let guess = if self.next < self.names.len() {
            self.next
        } else {
            0
        };
        let i = if right(guess) {
            guess
        } else {
            let hash = short::hash(name, self.seed);
            match self.places.find(hash, right) {
                Ok(i) => i,
                Err(_) if self.names.len() == 256 => return None,
                Err(at) => {
                    self.places.add(at, hash);
                    self.names.push((name.into(), 0));
                    self.names.len() - 1
                }
            }
        };
        self.next = i + 1;
        Some(i)
    }
    fn digits(&mut self) -> R<()> {
        let digits = self.rest.bytes().take_while(u8::is_ascii_digit).count();
        self.rest = &self.rest[digits..];
        if digits == 0 {
            Err("expected digits".into())
        } else {
            Ok(())
        }
    }
    /// A number in its usual form.
    fn usual(&mut self) -> Option<Value> {
        let bytes = self.rest.as_bytes();
        let start = usize::from(self.first()? == b'-');
        if !self.closed || bytes[start] == b'0' && bytes[start + 1].is_ascii_digit() {
            return None;
        }
        let (x, end) = match bytes::whole(bytes, 0)? {
            (_, point) if bytes[point] == b'.' => {
                let (x, end) = bytes::decimal(bytes, 0)?;
                (F64(x), end)
            }
            (x, end) => (Int(x), end),
        };
        if matches!(bytes[end], b'e' | b'E') {
            return None;
        }
        self.rest = &self.rest[end..];
        Some(x)
    }
    fn number(&mut self) -> R<Value> {
        if let Some(x) = self.usual() {
            return Ok(x);
        }
        let start = self.rest;
        self.take(b'-');
        if !self.take(b'0') {
            self.digits()?
        }
        let mut float = false;
        if self.take(b'.') {
            float = true;
            self.digits()?
        }
        if self.take(b'e') || self.take(b'E') {
            float = true;
            if !self.take(b'+') {
                self.take(b'-');
            }
            self.digits()?
        }
        let raw = &start[..start.len() - self.rest.len()];
        if float {
            finite(raw)
        } else {
            raw.parse()
                .map(Int)
                .map_err(|_| "integer out of range".into())
        }
    }
    fn value(&mut self, d: usize) -> R<Value> {
        if d > 64 {
            return Err("nesting exceeds 64".into());
        }
        self.space();
        if self.take(b'[') {
            let mut xs = vec![];
            self.space();
            if !self.take(b']') {
                loop {
                    xs.push(self.value(d + 1)?);
                    self.space();
                    if self.take(b']') {
                        break;
                    }
                    if !self.take(b',') {
                        return Err("expected comma".into());
                    }
                }
            }
            return Ok(array(xs));
        }
        if self.take(b'{') {
            let (mut fields, mut first) = (Fields::new(), None);
            self.space();
            if !self.take(b'}') {
                loop {
                    self.space();
                    let k = self.string()?;
                    self.space();
                    if !self.take(b':') {
                        return Err("expected colon".into());
                    }
                    let known = self.known(&k);
                    if fields.len() == 0
                        && let Some(i) = known
                    {
                        fields = Fields::with_room(self.names[i].1);
                        first = known
                    }
                    let k = known.map_or_else(|| (&*k).into(), |i| self.names[i].0.clone());
                    if fields.insert(k, self.value(d + 1)?).is_some() {
                        return Err("duplicate key".into());
                    }
                    self.space();
                    if self.take(b'}') {
                        break;
                    }
                    if !self.take(b',') {
                        return Err("expected comma".into());
                    }
                }
            }
            if let Some(i) = first {
                self.names[i].1 = fields.len()
            }
            return Ok(dict(fields));
        }
        if self.first() == Some(b'"') {
            return Ok(text(&*self.string()?));
        }
        for (word, v) in [("true", Bool(true)), ("false", Bool(false)), ("null", Unit)] {
            if let Some(t) = self.rest.strip_prefix(word) {
                self.rest = t;
                return Ok(v);
            }
        }
        self.number()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    /// A number at the end of the text is read digit by digit, one inside of it quickly.
    #[test]
    fn json_numbers_in_both_ways() {
        let show = |s: String| match decode(&s) {
            Ok(x) => match &x {
                Array(a) if a.len() == 1 => a.get(0).unwrap().show(),
                x => x.show(),
            },
            Err(e) => e.split(": ").last().unwrap().to_string(),
        };
        let all = "0 -0 7 -12 007 -01 1. .5 1.5 -0.0 0.1 1e3 1E-2 2.5e+1 1e - -. 00 0.10 1.e3 \
            123456789012345678 1234567890123456789 9223372036854775808 -9223372036854775808 \
            12345678901234567.5 0.30000000000000004 1e400 5-3 1.2.3 +1";
        let mut good = 0;
        for x in all.split_whitespace() {
            let (alone, inside) = (show(x.into()), show(format!("[{x}]")));
            if inside.starts_with("expected comma") {
                assert_eq!(alone, "trailing JSON data", "{x}");
                continue;
            }
            assert_eq!(alone, inside, "{x}");
            good += usize::from(inside.parse::<f64>().is_ok())
        }
        assert_eq!(good, 16);
    }
    #[test]
    fn json_names_and_texts() {
        let rows = r#"[{"b":1,"a":"x"},{"b":2,"a":"\u0e01\"\/"},{"a":[],"b":{"c":null}}]"#;
        let read = decode(rows).unwrap();
        let mut written = String::new();
        encode(&read, &mut written, 0).unwrap();
        let sorted = r#"[{"a":"x","b":1},{"a":"ก\"/","b":2},{"a":[],"b":{"c":null}}]"#;
        assert_eq!(written, sorted);
        for (bad, error) in [
            (r#"{"a":1,"a":2}"#, "JSON byte 13: duplicate key"),
            ("[\"a\u{1}\"]", "JSON byte 5: unescaped control character"),
            (r#"["abcdefghij"#, "JSON byte 13: unexpected end"),
            (r#"["\ud83d"]"#, "JSON byte 9: missing low surrogate"),
            (r#"["\x"]"#, "JSON byte 5: invalid escape"),
            ("[1 2]", "JSON byte 4: expected comma"),
            ("{\"a\" 1}", "JSON byte 6: expected colon"),
        ] {
            assert_eq!(decode(bad).unwrap_err(), error, "{bad}");
        }
    }
    fn abs(name: &str) -> OsString {
        std::env::temp_dir().join(name).into_os_string()
    }
    #[test]
    fn data_dir_follows_platform() {
        let home = abs("home");
        let xdg = abs("xdg");
        let appdata = abs("appdata");
        let got = |h: Option<&OsString>, x: Option<&OsString>, a: Option<&OsString>| {
            data_dir("demo", h.cloned(), x.cloned(), a.cloned())
        };
        if cfg!(windows) {
            assert_eq!(
                got(None, None, Some(&appdata)).unwrap(),
                std::path::Path::new(&appdata).join("demo")
            );
            assert_eq!(
                got(Some(&home), None, None).unwrap_err(),
                "APPDATA is unavailable"
            );
            assert_eq!(
                got(None, None, Some(&"relative".into())).unwrap_err(),
                "APPDATA is unavailable"
            );
        } else if cfg!(target_os = "macos") {
            let want = std::path::Path::new(&home).join("Library/Application Support/demo");
            assert_eq!(got(Some(&home), Some(&xdg), None).unwrap(), want);
            assert_eq!(got(Some(&home), None, None).unwrap(), want);
        } else {
            let from_home = std::path::Path::new(&home).join(".local/share/demo");
            assert_eq!(
                got(Some(&home), Some(&xdg), None).unwrap(),
                std::path::Path::new(&xdg).join("demo")
            );
            assert_eq!(got(Some(&home), None, None).unwrap(), from_home);
            assert_eq!(
                got(Some(&home), Some(&"relative".into()), None).unwrap(),
                from_home
            );
        }
        if !cfg!(windows) {
            assert_eq!(got(None, None, None).unwrap_err(), "HOME is unavailable");
        }
    }
}
