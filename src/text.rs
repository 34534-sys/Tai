// Number rounding and text helpers, shared by the interpreter and native programs.
use super::*;
use Value::{Array, Bool, F32, F64, Int, String as Text};
pub fn signature(name: &str) -> Option<(&'static [&'static str], &'static str)> {
    Some(match name {
        "int" | "round" => (&["number"], "Int"),
        "fixed" => (&["number", "Int"], "String"),
        "replace" => (&["String", "String", "String"], "String"),
        "starts_with" | "ends_with" => (&["String", "String"], "Bool"),
        "slice" => (&["", "Int", "Int"], ""),
        _ => return None,
    })
}
// Reject a known wrong first argument with the same words `call` uses at run time.
pub fn misuse(name: &str, ty: &str) -> Option<String> {
    let base = collection(ty).0;
    match name {
        _ if base.is_empty() => None,
        "int" | "round" | "fixed" if !matches!(base, "Int" | "Float32" | "Float64") => {
            Some(format!("{name} expects a number, got {base}"))
        }
        "slice" if !matches!(base, "String" | "Array") => {
            Some(format!("slice expects String or Array, got {base}"))
        }
        _ => None,
    }
}
fn finite(x: f64) -> R<f64> {
    if x.is_finite() {
        Ok(x)
    } else {
        Err("expected a finite number".into())
    }
}
fn whole(x: f64) -> R<Value> {
    // 2^63 is exact in f64, i64::MAX is not.
    if (-9223372036854775808.0..9223372036854775808.0).contains(&finite(x)?) {
        Ok(Int(x as i64))
    } else {
        Err("integer overflow".into())
    }
}
// Format the stored value. Rust rounds an exact tie to even, so move that case
// away from zero to agree with round().
fn fixed(x: f64, digits: usize) -> String {
    let mut out = format!("{x:.digits$}");
    // A tie has at most digits + 1 binary places, so one more decimal is exact.
    let scaled = x * 2f64.powi(digits as i32 + 1);
    if scaled.is_finite() && scaled.fract() == 0. {
        let exact = format!("{x:.*}", digits + 1);
        if let Some(cut) = exact.strip_suffix('5') {
            let mut s = cut.trim_end_matches('.').as_bytes().to_vec();
            let mut i = s.len();
            loop {
                if i == 0 || s[i - 1] == b'-' {
                    s.insert(i, b'1');
                    break;
                }
                i -= 1;
                match s[i] {
                    b'.' => {}
                    b'9' => s[i] = b'0',
                    _ => {
                        s[i] += 1;
                        break;
                    }
                }
            }
            out = s.into_iter().map(char::from).collect();
        }
    }
    if out.starts_with('-') && !out.bytes().any(|c| matches!(c, b'1'..=b'9')) {
        out.remove(0);
    }
    out
}
fn range(len: usize, start: i64, end: i64) -> R<std::ops::Range<usize>> {
    match (usize::try_from(start), usize::try_from(end)) {
        (Ok(a), Ok(b)) if a <= b && b <= len => Ok(a..b),
        _ => Err(format!(
            "slice out of bounds, got {start} to {end} for length {len}"
        )),
    }
}
pub fn call(name: &str, args: &[Value]) -> R<Value> {
    let text = |s: String| Ok(Text(Rc::new(s)));
    match (name, args) {
        ("int" | "round", [Int(x)]) => Ok(Int(*x)),
        ("int", [x @ (F32(_) | F64(_))]) => whole(x.num()?.trunc()),
        ("round", [x @ (F32(_) | F64(_))]) => whole(x.num()?.round()),
        ("fixed", [x @ (Int(_) | F32(_) | F64(_)), Int(digits)]) => {
            let digits = usize::try_from(*digits)
                .ok()
                .filter(|d| *d <= 15)
                .ok_or("fixed expects 0 to 15 digits")?;
            match x {
                // Large Int values do not fit f64 exactly.
                Int(x) if digits == 0 => text(x.to_string()),
                Int(x) => text(format!("{x}.{}", "0".repeat(digits))),
                _ => text(fixed(finite(x.num()?)?, digits)),
            }
        }
        ("replace", [Text(_), Text(old), Text(_)]) if old.is_empty() => {
            Err("replace needs text to look for, got an empty String".into())
        }
        ("replace", [Text(s), Text(old), Text(new)]) => text(s.replace(old.as_str(), new)),
        ("starts_with", [Text(s), Text(part)]) => Ok(Bool(s.starts_with(part.as_str()))),
        ("ends_with", [Text(s), Text(part)]) => Ok(Bool(s.ends_with(part.as_str()))),
        ("slice", [Text(s), Int(a), Int(b)]) => {
            let r = range(s.chars().count(), *a, *b)?;
            text(s.chars().skip(r.start).take(r.len()).collect())
        }
        ("slice", [Array(v), Int(a), Int(b)]) => {
            let r = range(v.len(), *a, *b)?;
            Ok(Array(Rc::new(match v.as_ref() {
                Buffer::Int(v) => Buffer::Int(v[r].to_vec()),
                Buffer::Real(v) => Buffer::Real(v[r].to_vec()),
                Buffer::Mixed(v) => Buffer::Mixed(v[r].to_vec()),
                Buffer::Categories(ids, names) => {
                    Buffer::Categories(ids[r].to_vec(), names.clone())
                }
            })))
        }
        _ => {
            let (types, _) = signature(name).ok_or_else(|| format!("unknown function '{name}'"))?;
            if types.len() != args.len() {
                return Err(format!("{name} expects {} arguments", types.len()));
            }
            if let Some(e) = misuse(name, args[0].ty()) {
                return Err(e);
            }
            for (x, t) in args.iter().zip(types) {
                if !t.is_empty() && *t != "number" {
                    x.check(t)?
                }
            }
            Err(format!("invalid arguments for {name}"))
        }
    }
}
