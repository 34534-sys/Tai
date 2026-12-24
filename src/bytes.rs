// Numbers and fields in a text, found byte by byte. Anything unusual gives nothing, and a
// slower way then finds the same value or the error.
use std::borrow::Cow;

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
