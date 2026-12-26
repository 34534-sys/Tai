use super::{Fields, R, Rc, Str, Value};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};
const HEADER: usize = 16384;
const BODY: usize = 1 << 20;
pub type Http<T> = Result<T, u16>;
fn txt(s: impl Into<Str>) -> Value {
    Value::String(s.into())
}
fn dict(d: Fields) -> Value {
    Value::Dict(Rc::new(d))
}
/// `limit` caps the body size (413 past it); `bad_host` is the status for a Host header
/// that does not name this server (the browser window answers 403, `serve` 400).
fn parse(head: &str, port: u16, limit: usize, bad_host: u16) -> Http<(Fields, usize)> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next().ok_or(400u16)?.split(' ');
    let (Some(method), Some(target), Some("HTTP/1.1"), None) =
        (first.next(), first.next(), first.next(), first.next())
    else {
        return Err(400);
    };
    if !matches!(
        method,
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
    ) {
        return Err(405);
    }
    if !target.starts_with('/')
        || target.contains('#')
        || !target.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(400);
    }
    let (path, q) = target.split_once('?').unwrap_or((target, ""));
    let mut headers = Fields::new();
    let mut length = None;
    let mut host = false;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(400u16)?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            || value.bytes().any(|b| (b < 32 && b != 9) || b == 127)
        {
            return Err(400);
        }
        let name = name.to_ascii_lowercase();
        let value = value.trim_matches([' ', '\t']);
        match name.as_str() {
            "host" => {
                host = value == format!("127.0.0.1:{port}")
                    || value.eq_ignore_ascii_case(&format!("localhost:{port}"))
                    || (port == 80 && matches!(value, "localhost" | "127.0.0.1"));
            }
            "origin"
                if value != format!("http://localhost:{port}")
                    && value != format!("http://127.0.0.1:{port}") =>
            {
                return Err(403);
            }
            "transfer-encoding" => return Err(400),
            "expect" => return Err(417),
            "content-length" => {
                if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(400);
                }
                let size = value.parse::<usize>().map_err(|_| 413u16)?;
                if size > limit {
                    return Err(413);
                }
                length = Some(size);
            }
            _ => {}
        }
        if headers.insert(name.into(), txt(value)).is_some() || headers.len() > 100 {
            return Err(400);
        }
    }
    if !host {
        return Err(bad_host);
    }
    if length.is_none() && matches!(method, "POST" | "PUT" | "PATCH") {
        return Err(411);
    }
    Ok((
        Fields::from([
            ("method".into(), txt(method)),
            ("path".into(), txt(path)),
            ("query".into(), txt(q)),
            ("headers".into(), dict(headers)),
        ]),
        length.unwrap_or(0),
    ))
}
/// Reads one request (3 s deadline) into a Dict with method, path, query, headers, body.
pub fn request(s: &mut TcpStream, port: u16, limit: usize, bad_host: u16) -> Http<Value> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut read = |buf: &mut [u8]| -> Http<usize> {
        let left = deadline
            .checked_duration_since(Instant::now())
            .ok_or(408u16)?;
        s.set_read_timeout(Some(left)).map_err(|_| 408u16)?;
        match s.read(buf) {
            Ok(0) => Err(400),
            Ok(n) => Ok(n),
            Err(_) => Err(408),
        }
    };
    let mut bytes = [0u8; HEADER];
    let mut used: usize = 0;
    let end = loop {
        let start = used.saturating_sub(3);
        used += read(&mut bytes[used..])?;
        if let Some(i) = bytes[start..used].windows(4).position(|w| w == b"\r\n\r\n") {
            break start + i;
        }
        if used == HEADER {
            return Err(431);
        }
    };
    let (mut fields, len) = parse(
        std::str::from_utf8(&bytes[..end]).map_err(|_| 400u16)?,
        port,
        limit,
        bad_host,
    )?;
    let mut body = vec![0; len];
    let mut got = len.min(used - end - 4);
    body[..got].copy_from_slice(&bytes[end + 4..end + 4 + got]);
    while got < len {
        got += read(&mut body[got..])?
    }
    fields.insert(
        "body".into(),
        txt(String::from_utf8(body).map_err(|_| 400u16)?),
    );
    Ok(dict(fields))
}
fn response(v: Value) -> Http<(u16, &'static str, Str)> {
    match (v.part("status"), v.part("json"), v.part("body")) {
        (Some(Value::Int(code @ 200..=599)), Some(Value::Bool(json)), Some(Value::String(s))) => {
            let mime = match v.part("format") {
                Some(Value::String(v)) if **v == *"html" => "text/html",
                Some(Value::String(v)) if **v == *"css" => "text/css",
                _ if *json => "application/json",
                _ => "text/plain",
            };
            Ok((*code as u16, mime, s.clone()))
        }
        _ => Err(500),
    }
}
fn handle(
    s: &mut TcpStream,
    port: u16,
    f: &mut impl FnMut(Value) -> R<Value>,
) -> std::io::Result<()> {
    s.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut head = false;
    let result = request(s, port, BODY, 400).and_then(|req| {
        head = matches!(req.part("method"), Some(Value::String(m)) if **m == *"HEAD");
        // The visitor only learns that it went wrong, and the owner of the program why.
        let place = ["method", "path"].map(|k| match req.part(k) {
            Some(Value::String(x)) => x.escape_debug().to_string(),
            _ => String::new(),
        });
        let told = |why: &str| {
            let _ = writeln!(std::io::stderr(), "{}: {why}", place.join(" "));
            500
        };
        let made = f(req).map_err(|e| told(&e))?;
        response(made).map_err(|_| {
            told("the function must give json_response, text_response, html_response or css_response")
        })
    });
    let (code, mime, body) =
        result.unwrap_or_else(|c| (c, "application/json", format!("{{\"error\":{c}}}").into()));
    let policy = if mime == "text/html" {
        "Content-Security-Policy: default-src 'none'; style-src 'self'; img-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'\r\n"
    } else {
        ""
    };
    let empty = matches!(code, 204 | 205 | 304);
    let size = if matches!(code, 204 | 304) {
        String::new()
    } else {
        format!("Content-Length: {}\r\n", if empty { 0 } else { body.len() })
    };
    let allow = if code == 405 {
        "Allow: GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS\r\n"
    } else {
        ""
    };
    let body = if head || empty { "" } else { body.as_str() };
    write_response(
        s,
        code,
        mime,
        &format!("{size}{allow}{policy}"),
        body.as_bytes(),
    )
}
/// Writes a complete `Connection: close` response. `extra` holds additional header lines,
/// each ending in CRLF (including Content-Length when the caller wants one).
pub fn write_response(
    s: &mut TcpStream,
    code: u16,
    mime: &str,
    extra: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::new(s);
    write!(
        out,
        "HTTP/1.1 {code} \r\nContent-Type: {mime}; charset=utf-8\r\n{extra}Connection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n"
    )?;
    out.write_all(body)?;
    out.flush()
}
pub fn serve(port: i64, count: Option<i64>, mut f: impl FnMut(Value) -> R<Value>) -> R<Value> {
    let port = u16::try_from(port).map_err(|_| "expected port 0..65535")?;
    if count.is_some_and(|n| n < 1) {
        return Err("expected positive connection count".into());
    }
    super::allow::serve("serve")?;
    let server =
        TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).map_err(|e| match e.kind() {
            std::io::ErrorKind::AddrInUse => {
                format!("port {port} is in use by another program, choose another one")
            }
            _ => format!("port {port}: {}", super::reason(&e)),
        })?;
    let port = server.local_addr().map_err(|e| e.to_string())?.port();
    eprintln!("Tai listening http://127.0.0.1:{port}");
    for stream in server
        .incoming()
        .take(count.map_or(usize::MAX, |n| n as usize))
    {
        let mut s = stream.map_err(|e| e.to_string())?;
        let _ = handle(&mut s, port, &mut f);
    }
    Ok(Value::Unit)
}
