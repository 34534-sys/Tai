// Single bits of a whole number, its hexadecimal digits, and the numbers behind letters and
// bytes. Shared by the interpreter and native programs.
use super::*;
use Value::{Array, Int, String as Text};
pub fn signature(name: &str, count: usize) -> Option<(&'static [&'static str], &'static str)> {
    Some(match name {
        "bit_and" | "bit_or" | "bit_xor" | "shift_left" | "shift_right" => (&["Int", "Int"], "Int"),
        "bit_not" => (&["Int"], "Int"),
        "hex" if count == 2 => (&["Int", "Int"], "String"),
        "hex" => (&["Int"], "String"),
        "parse_hex" => (&["String"], "Int"),
        "codes" | "to_bytes" => (&["String"], "Array<Int>"),
        "from_codes" | "from_bytes" => (&["Array"], "String"),
        _ => return None,
    })
}
/// The function itself. Each has the same name here.
pub fn direct(name: &str) -> Option<Direct> {
    Some(match name {
        "bit_and" => bit_and,
        "bit_or" => bit_or,
        "bit_xor" => bit_xor,
        "bit_not" => bit_not,
        "shift_left" => shift_left,
        "shift_right" => shift_right,
        "hex" => hex,
        "parse_hex" => parse_hex,
        "codes" => codes,
        "from_codes" => from_codes,
        "to_bytes" => to_bytes,
        "from_bytes" => from_bytes,
        _ => return None,
    })
}
#[cold]
fn misused(name: &str, args: &[Value]) -> String {
    let (types, _) = signature(name, args.len()).expect("a function of this file");
    if types.len() != args.len() {
        return format!("{name} expects {} arguments", types.len());
    }
    let wrong = args.iter().zip(types).find_map(|(x, t)| x.check(t).err());
    wrong.unwrap_or_else(|| format!("invalid arguments to {name}"))
}
fn two(name: &str, args: &[Value]) -> R<(i64, i64)> {
    match args {
        [Int(a), Int(b)] => Ok((*a, *b)),
        _ => Err(misused(name, args)),
    }
}
pub fn bit_and(args: &[Value]) -> R<Value> {
    two("bit_and", args).map(|(a, b)| Int(a & b))
}
pub fn bit_or(args: &[Value]) -> R<Value> {
    two("bit_or", args).map(|(a, b)| Int(a | b))
}
pub fn bit_xor(args: &[Value]) -> R<Value> {
    two("bit_xor", args).map(|(a, b)| Int(a ^ b))
}
pub fn bit_not(args: &[Value]) -> R<Value> {
    match args {
        [Int(a)] => Ok(Int(!a)),
        _ => Err(misused("bit_not", args)),
    }
}
/// The bits that go out on the left are lost.
pub fn shift_left(args: &[Value]) -> R<Value> {
    let (a, places) = two("shift_left", args)?;
    Ok(Int(a << shifted(places)?))
}
/// The sign stays, so this halves a number and rounds down.
pub fn shift_right(args: &[Value]) -> R<Value> {
    let (a, places) = two("shift_right", args)?;
    Ok(Int(a >> shifted(places)?))
}
fn shifted(places: i64) -> R<i64> {
    match places {
        0..=63 => Ok(places),
        _ => Err("a shift must be 0 to 63 places".into()),
    }
}
/// Lower case digits, with zeros in front up to the wanted number of them.
pub fn hex(args: &[Value]) -> R<Value> {
    let (x, digits) = match args {
        [Int(x)] => (*x, 1),
        [Int(x), Int(digits @ 1..=16)] => (*x, *digits as usize),
        [Int(_), Int(digits)] => return Err(format!("hex expects 1 to 16 digits, got {digits}")),
        _ => return Err(misused("hex", args)),
    };
    let sign = if x < 0 { "-" } else { "" };
    Ok(Text(
        format!("{sign}{:0digits$x}", x.unsigned_abs())
            .as_str()
            .into(),
    ))
}
pub fn parse_hex(args: &[Value]) -> R<Value> {
    let [Text(s)] = args else {
        return Err(misused("parse_hex", args));
    };
    let all = s.trim();
    let digits = all.strip_prefix('-').unwrap_or(all);
    let digits = digits.strip_prefix("0x").unwrap_or(digits);
    // The parser of numbers takes signs too.
    let plain = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_hexdigit());
    if !plain {
        return Err("invalid hexadecimal number".into());
    }
    let sign = if all.starts_with('-') { "-" } else { "" };
    let x = i64::from_str_radix(&format!("{sign}{digits}"), 16);
    x.map(Int).map_err(|_| "integer overflow".into())
}
fn numbers(all: impl Iterator<Item = i64>) -> Value {
    Array(Rc::new(Buffer::Int(all.collect())))
}
/// The Unicode number of each character.
pub fn codes(args: &[Value]) -> R<Value> {
    match args {
        [Text(s)] => Ok(numbers(s.chars().map(|c| i64::from(u32::from(c))))),
        _ => Err(misused("codes", args)),
    }
}
pub fn from_codes(args: &[Value]) -> R<Value> {
    let [Array(all)] = args else {
        return Err(misused("from_codes", args));
    };
    let mut out = String::with_capacity(all.len());
    for x in all.iter() {
        let Int(x) = x else {
            return Err(x.unexpected("Int"));
        };
        let c = u32::try_from(x).ok().and_then(char::from_u32);
        out.push(c.ok_or_else(|| format!("{x} is not the code of a character"))?)
    }
    Ok(Text(out.as_str().into()))
}
/// The bytes of a text in a file, 0 to 255 each.
pub fn to_bytes(args: &[Value]) -> R<Value> {
    match args {
        [Text(s)] => Ok(numbers(s.bytes().map(i64::from))),
        _ => Err(misused("to_bytes", args)),
    }
}
pub fn from_bytes(args: &[Value]) -> R<Value> {
    let [Array(all)] = args else {
        return Err(misused("from_bytes", args));
    };
    let bytes = bytes_of(all)?;
    match std::str::from_utf8(&bytes) {
        Ok(s) => Ok(Text(s.into())),
        Err(e) => Err(format!(
            "no text in UTF-8, look at byte {}",
            e.valid_up_to()
        )),
    }
}
/// What a file gets from a list of numbers.
pub fn bytes_of(all: &Buffer) -> R<Vec<u8>> {
    let byte = |x: i64| u8::try_from(x).map_err(|_| format!("a byte must be 0 to 255, got {x}"));
    match all {
        Buffer::Int(v) => v.iter().map(|&x| byte(x)).collect(),
        all => all
            .iter()
            .map(|x| match x {
                Int(x) => byte(x),
                x => Err(x.unexpected("Int")),
            })
            .collect(),
    }
}
pub fn of_bytes(all: &[u8]) -> Value {
    numbers(all.iter().map(|&b| i64::from(b)))
}
