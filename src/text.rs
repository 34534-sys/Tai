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
fn with_digits(x: f64, digits: usize) -> String {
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
/// The function itself, for a place that calls it often.
pub(super) fn direct(name: &str) -> Option<Direct> {
    Some(match name {
        "int" => int,
        "round" => round,
        "fixed" => fixed,
        "replace" => replace,
        "starts_with" => starts_with,
        "ends_with" => ends_with,
        "slice" => slice,
        _ => return None,
    })
}
pub fn call(name: &str, args: &[Value]) -> R<Value> {
    match direct(name) {
        Some(f) => f(args),
        None => Err(format!("unknown function '{name}'")),
    }
}
#[cold]
fn misused(name: &str, args: &[Value]) -> R<Value> {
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
pub fn int(args: &[Value]) -> R<Value> {
    match args {
        [Int(x)] => Ok(Int(*x)),
        [x @ (F32(_) | F64(_))] => whole(x.num()?.trunc()),
        _ => misused("int", args),
    }
}
pub fn round(args: &[Value]) -> R<Value> {
    match args {
        [Int(x)] => Ok(Int(*x)),
        [x @ (F32(_) | F64(_))] => whole(x.num()?.round()),
        _ => misused("round", args),
    }
}
pub fn fixed(args: &[Value]) -> R<Value> {
    let [x @ (Int(_) | F32(_) | F64(_)), Int(digits)] = args else {
        return misused("fixed", args);
    };
    let digits = usize::try_from(*digits)
        .ok()
        .filter(|d| *d <= 15)
        .ok_or("fixed expects 0 to 15 digits")?;
    let s = match x {
        // Large Int values do not fit f64 exactly.
        Int(x) if digits == 0 => x.to_string(),
        Int(x) => format!("{x}.{}", "0".repeat(digits)),
        _ => with_digits(finite(x.num()?)?, digits),
    };
    Ok(Text(s.into()))
}
pub fn replace(args: &[Value]) -> R<Value> {
    let [Text(s), Text(old), Text(new)] = args else {
        return misused("replace", args);
    };
    if old.is_empty() {
        return Err("replace needs text to look for, got an empty String".into());
    }
    let Some(first) = short::find(s, old) else {
        return Ok(Text(s.clone()));
    };
    // Counting single bytes is much faster than growing a long text.
    let mut more = 0;
    if old.len() == 1 && new.len() > 1 && s.len() > 1000 {
        short::places(s, old, |_| more += new.len() - 1)
    }
    let mut out = Str::with_room(s.len() + more);
    out.push_str(&s[..first]);
    let mut from = first;
    short::places(&s[first..], old, |at| {
        out.push_str(&s[from..first + at]);
        out.push_str(new);
        from = first + at + old.len()
    });
    out.push_str(&s[from..]);
    Ok(Text(out))
}
pub fn starts_with(args: &[Value]) -> R<Value> {
    let [Text(s), Text(part)] = args else {
        return misused("starts_with", args);
    };
    let first = s.as_bytes().get(..part.len());
    Ok(Bool(first.is_some_and(|x| short::same(x, part.as_bytes()))))
}
pub fn ends_with(args: &[Value]) -> R<Value> {
    let [Text(s), Text(part)] = args else {
        return misused("ends_with", args);
    };
    let from = s.len().checked_sub(part.len());
    let same = |i: usize| short::same(&s.as_bytes()[i..], part.as_bytes());
    Ok(Bool(from.is_some_and(same)))
}
pub fn slice(args: &[Value]) -> R<Value> {
    match args {
        [Text(s), Int(a), Int(b)] => {
            let r = range(s.count(), *a, *b)?;
            Ok(Text(s.part(r.start, r.end)))
        }
        [Array(v), Int(a), Int(b)] => {
            let r = range(v.len(), *a, *b)?;
            Ok(Array(Rc::new(v.part(r))))
        }
        _ => misused("slice", args),
    }
}
/// The same for a value that nobody needs any more afterwards. An array with one owner keeps
/// its place in memory.
pub fn cut(x: &mut Value, start: i64, end: i64) -> R<()> {
    if let Array(items) = x
        && let Some(items) = Rc::get_mut(items)
    {
        items.keep(range(items.len(), start, end)?)
    } else {
        *x = slice(&[x.clone(), Int(start), Int(end)])?
    }
    Ok(())
}
