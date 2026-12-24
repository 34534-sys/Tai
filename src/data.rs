use super::*;
use Value::{Array, Bool, Dict, F64, Int, String as Text, Struct, Unit};
use std::{borrow::Cow, io::Write as _};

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
        "contains" => (&["String", "String"], "Bool"),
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
    let (ok, value, error) = match r {
        Ok(v) => (true, v, text("")),
        Err(e) => (false, Unit, text(e)),
    };
    dict(Fields::from([
        ("ok".into(), Bool(ok)),
        ("value".into(), value),
        ("error".into(), error),
    ]))
}
// Pick the per-user data folder for the running OS from the environment values.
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
        _ => misused("contains"),
    }
}
pub fn split(v: &[Value]) -> R<Value> {
    let [Text(s), Text(p)] = v else {
        return misused("split");
    };
    if p.is_empty() {
        return Ok(array(s.split("").map(text).collect()));
    }
    let (mut parts, mut rest) = (Vec::with_capacity(4), s.as_str());
    while let Some(at) = short::find(rest, p) {
        parts.push(text(&rest[..at]));
        rest = &rest[at + p.len()..]
    }
    parts.push(text(rest));
    Ok(Array(Rc::new(Buffer::Mixed(parts))))
}
pub fn join(v: &[Value]) -> R<Value> {
    let [Array(xs), Text(p)] = v else {
        return misused("join");
    };
    let mut size = 0;
    for x in xs.iter() {
        let Text(s) = x else {
            return Err("join expects strings".into());
        };
        size += s.len() + p.len()
    }
    let mut out = Str::with_room(size);
    for (i, x) in xs.iter().enumerate() {
        if i != 0 {
            out.push_str(p)
        }
        if let Text(s) = x {
            out.push_str(&s)
        }
    }
    Ok(Text(out))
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
            if name.trim().is_empty()
                || name.contains(['/', '\\', '\0'])
                || matches!(name.as_str(), "." | "..")
            {
                return Err("expected an application name".into());
            }
            let path = data_dir(
                name,
                std::env::var_os("HOME"),
                std::env::var_os("XDG_DATA_HOME"),
                std::env::var_os("APPDATA"),
            )?;
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            Ok(text(path.to_str().ok_or("invalid application path")?))
        }
        ("args", []) => Ok(array(args.iter().cloned().map(text).collect())),
        ("read_text", [Text(path)]) => std::fs::read_to_string(path.as_str())
            .map(text)
            .map_err(|e| format!("{path}: {e}")),
        ("write_text", [Text(path), Text(body)]) => {
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path.as_str())
                .map_err(|e| format!("{path}: {e}"))?;
            f.write_all(body.as_bytes())
                .map_err(|e| format!("{path}: {e}"))?;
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
// One byte-oriented parser for strings and buffered files. Record delimiters
// inside quotes are data. UTF-8 conversion happens once per completed cell.
pub(super) fn records(mut input: impl std::io::BufRead) -> R<impl Iterator<Item = R<Value>>> {
    if input
        .fill_buf()
        .map_err(|e| e.to_string())?
        .starts_with(b"\xef\xbb\xbf")
    {
        input.consume(3)
    }
    let mut bytes = input.bytes().peekable();
    let mut record = 0usize;
    Ok(std::iter::from_fn(move || {
        bytes.peek()?;
        record += 1;
        let row = (|| -> R<Value> {
            let mut fields = Vec::new();
            loop {
                let mut value = Vec::new();
                let mut quoted = matches!(bytes.peek(), Some(Ok(b'"')));
                if quoted {
                    bytes.next();
                }
                let mut closed = false;
                loop {
                    let c = bytes.next().transpose().map_err(|e| e.to_string())?;
                    if quoted {
                        match c {
                            Some(b'"') if matches!(bytes.peek(), Some(Ok(b'"'))) => {
                                bytes.next();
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
                            fields
                                .push(text(String::from_utf8(value).map_err(|_| "invalid UTF-8")?));
                            if c == Some(b',') {
                                break;
                            }
                            if c == Some(b'\r') && matches!(bytes.peek(), Some(Ok(b'\n'))) {
                                bytes.next();
                            }
                            return Ok(array(fields));
                        }
                        Some(b'"') => return Err("unexpected quote".into()),
                        Some(_) if closed => return Err("unexpected character after quote".into()),
                        Some(x) => value.push(x),
                    }
                }
            }
        })();
        Some(row.map_err(|e| format!("CSV record {record}: {e}")))
    }))
}
fn csv(s: &str) -> R<Value> {
    Ok(array(records(s.as_bytes())?.collect::<R<_>>()?))
}
pub fn rows(path: Value) -> R<impl Iterator<Item = R<Value>>> {
    let Text(path) = path else {
        return Err("csv_rows expects a path".into());
    };
    let file = std::fs::File::open(path.as_str()).map_err(|e| format!("{path}: {e}"))?;
    records(std::io::BufReader::new(file))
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
fn encode_csv(rows: &Buffer) -> R<Value> {
    let mut out = String::new();
    for row in rows.iter() {
        let Array(fields) = row else {
            return Err("CSV expects rows of fields".into());
        };
        if fields.len() == 0 {
            return Err("CSV row has no fields".into());
        }
        for (i, v) in fields.iter().enumerate() {
            if i != 0 {
                out.push(',')
            }
            if !matches!(v, Text(_) | Int(_) | Bool(_) | F64(_) | Value::F32(_)) {
                return Err("CSV expects scalar fields".into());
            }
            out.push_str(&csv_field(&v.show()));
        }
        out.push_str("\r\n")
    }
    Ok(text(out))
}
fn quote(s: &str, out: &mut String) {
    use std::fmt::Write;
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c < ' ' => write!(out, "\\u{:04x}", c as u32).unwrap(),
            _ => out.push(c),
        }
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
            for (i, x) in xs.iter().enumerate() {
                if i != 0 {
                    out.push(',')
                }
                encode(&x, out, d + 1)?
            }
            out.push(']')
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
        _ => return Err("JSON cannot encode a task, matrix or non-finite number".into()),
    }
    Ok(())
}
struct Json<'a> {
    rest: &'a str,
    /// Names seen, because rows of data repeat the same ones.
    names: std::collections::HashSet<Rc<str>>,
}
fn decode(s: &str) -> R<Value> {
    let mut p = Json {
        rest: s,
        names: Default::default(),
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
impl Json<'_> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\n', '\r', '\t'])
    }
    fn take(&mut self, c: char) -> bool {
        if let Some(t) = self.rest.strip_prefix(c) {
            self.rest = t;
            true
        } else {
            false
        }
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
    fn string(&mut self) -> R<String> {
        if !self.take('"') {
            return Err("expected quoted string".into());
        }
        let mut out = String::new();
        loop {
            match self.next()? {
                '"' => return Ok(out),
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
                            if !self.take('\\') || !self.take('u') {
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
                c if c < ' ' => return Err("unescaped control character".into()),
                c => out.push(c),
            }
        }
    }
    fn shared(&mut self, name: String) -> Rc<str> {
        if let Some(known) = self.names.get(name.as_str()) {
            return known.clone();
        }
        let new: Rc<str> = name.into();
        if self.names.len() < 256 {
            self.names.insert(new.clone());
        }
        new
    }
    fn digits(&mut self) -> R<()> {
        let old = self.rest;
        self.rest = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        if old.len() == self.rest.len() {
            Err("expected digits".into())
        } else {
            Ok(())
        }
    }
    fn number(&mut self) -> R<Value> {
        let start = self.rest;
        self.take('-');
        if !self.take('0') {
            self.digits()?
        }
        let mut float = false;
        if self.take('.') {
            float = true;
            self.digits()?
        }
        if self.take('e') || self.take('E') {
            float = true;
            if !self.take('+') {
                self.take('-');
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
        if self.take('[') {
            let mut xs = vec![];
            self.space();
            if !self.take(']') {
                loop {
                    xs.push(self.value(d + 1)?);
                    self.space();
                    if self.take(']') {
                        break;
                    }
                    if !self.take(',') {
                        return Err("expected comma".into());
                    }
                }
            }
            return Ok(array(xs));
        }
        if self.take('{') {
            let mut fields = Fields::new();
            self.space();
            if !self.take('}') {
                loop {
                    self.space();
                    let k = self.string()?;
                    self.space();
                    if !self.take(':') {
                        return Err("expected colon".into());
                    }
                    if fields.insert(self.shared(k), self.value(d + 1)?).is_some() {
                        return Err("duplicate key".into());
                    }
                    self.space();
                    if self.take('}') {
                        break;
                    }
                    if !self.take(',') {
                        return Err("expected comma".into());
                    }
                }
            }
            return Ok(dict(fields));
        }
        if self.rest.starts_with('"') {
            return Ok(text(self.string()?));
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
