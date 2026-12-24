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
    // Large Int values do not fit f64 exactly.
    if let Int(x) = x {
        const ZEROS: &str = ".000000000000000";
        let mut out = Str::with_room(20 + ZEROS.len());
        out.push_int(*x);
        if digits > 0 {
            out.push_str(&ZEROS[..digits + 1])
        }
        return Ok(Text(out));
    }
    let x = finite(x.num()?)?;
    Ok(Text(match Decimal::rounded(x, digits) {
        Some(s) => s.as_str().into(),
        None => with_digits(x, digits).into(),
    }))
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
/// The same for an array that nobody needs any more afterwards. With one owner it keeps its
/// place in memory.
pub fn cut(items: &mut Rc<Buffer>, start: i64, end: i64) -> R<()> {
    let places = range(items.len(), start, end)?;
    match Rc::get_mut(items) {
        Some(items) => items.keep(places),
        None => *items = Rc::new(items.part(places)),
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    // The quick way against the digits of the exact value.
    #[test]
    fn rounded_like_the_exact_value() {
        let mut seed = 9u64;
        let mut next = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            seed >> 11
        };
        let (mut quick, mut ties) = (0, 0);
        let mut check = |x: f64| {
            for x in [x, -x] {
                for digits in 0..=15 {
                    let exact = with_digits(x, digits);
                    if let Some(ours) = Decimal::rounded(x, digits) {
                        assert_eq!(ours.as_str(), exact, "{x:e} {digits}");
                        quick += 1
                    } else {
                        assert!(
                            x.abs() * 10f64.powi(digits as i32) >= 9e15,
                            "{x:e} {digits}"
                        )
                    }
                    let Ok(Text(text)) = fixed(&[F64(x), Int(digits as i64)]) else {
                        panic!("no text for {x:e}")
                    };
                    assert_eq!(*text, *exact)
                }
            }
        };
        for x in [
            0.,
            1.,
            9.5,
            99.995,
            0.999_999_999_999_999_9,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
            f64::MAX,
            2f64.powi(-74),
            2f64.powi(-75),
            2f64.powi(53) - 1.,
            2f64.powi(53),
            18_446.744_073_709_55,
            18_446.744_073_709_552,
            184_467_440_737_095_516.,
        ] {
            check(x);
            check(x.next_down());
            if x < f64::MAX {
                check(x.next_up())
            }
        }
        for i in 0..6_000 {
            // A half of the last digit, exactly, then numbers of all sizes.
            let half = (next() % 1_000_000) as f64 / 2f64.powi(1 + i % 16);
            ties += usize::from(half.fract() != 0.);
            check(half);
            check((next() % 100_000_000) as f64 / 10f64.powi((next() % 9) as i32));
            check(half.next_up());
            let size = 1023 + next() % 160 - 100;
            check(f64::from_bits(size << 52 | next() >> 1))
        }
        assert!(quick > 400_000 && ties > 3_000, "{quick} {ties}");
        for (x, digits, text) in [(7, 0, "7"), (-7, 2, "-7.00"), (i64::MIN, 15, "")] {
            let Ok(Text(ours)) = fixed(&[Int(x), Int(digits)]) else {
                panic!("no text for {x}")
            };
            match text {
                "" => assert_eq!(*ours, *format!("{x}.{}", "0".repeat(15))),
                _ => assert_eq!(*ours, *text),
            }
        }
    }
}
