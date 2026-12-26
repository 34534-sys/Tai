// Functions that look at all values of an Array or Dict, and reading from the keyboard. Shared
// by the interpreter and native programs. A program's own function of the same name wins.
use super::*;
use Value::{Array, Bool, F32, F64, Int, Missing, String as Text};
use std::cmp::Ordering::{self, Equal, Greater, Less};
/// How many values `max` and `min` compare when they are not in an Array.
const MOST: usize = 16;
pub fn signature(name: &str, count: usize) -> Option<(&'static [&'static str], &'static str)> {
    Some(match name {
        "sort" if count == 2 => (&["Array", "String"], "Array"),
        "sort" => (&["Array"], "Array"),
        "keys" => (&["Dict"], "Array<String>"),
        "values" => (&["Dict"], "Array"),
        "max" | "min" if count < 2 => (&["Array"], ""),
        "max" | "min" => (&[""; MOST][..count.min(MOST)], ""),
        "input" if count == 0 => (&[], "String"),
        "input" => (&["String"], "String"),
        _ => return None,
    })
}
/// The function itself, for a place that calls it often.
pub(super) fn direct(name: &str) -> Option<Direct> {
    Some(match name {
        "sort" => sort,
        "max" => max,
        "min" => min,
        "keys" => keys,
        "values" => values,
        "input" => input,
        _ => return None,
    })
}
#[cold]
fn misused(name: &str, args: &[Value]) -> String {
    let (types, _) = signature(name, args.len()).unwrap_or((&[], ""));
    if types.len() != args.len() {
        return format!("{name} expects {} arguments", types.len());
    }
    let wrong = args.iter().zip(types).find_map(|(x, t)| x.check(t).err());
    wrong.unwrap_or_else(|| format!("invalid arguments for {name}"))
}
/// Compares exactly, also numbers that no decimal can hold.
fn whole_and_real(a: i64, b: f64) -> Ordering {
    if b >= 9223372036854775808.0 {
        Less
    } else if b < -9223372036854775808.0 {
        Greater
    } else {
        let rest = b.fract();
        a.cmp(&(b as i64)).then(if rest > 0. {
            Less
        } else if rest < 0. {
            Greater
        } else {
            Equal
        })
    }
}
/// What is not a number comes after all numbers.
fn reals(a: f64, b: f64) -> Ordering {
    let order = a.partial_cmp(&b);
    order.unwrap_or_else(|| a.is_nan().cmp(&b.is_nan()))
}
fn order(name: &str, a: &Value, b: &Value) -> R<Ordering> {
    let real = |x: &Value| match x {
        F32(x) => Some(f64::from(*x)),
        F64(x) => Some(*x),
        _ => None,
    };
    Ok(match (a, b) {
        (Int(a), Int(b)) => a.cmp(b),
        (Text(a), Text(b)) => a.cmp(b),
        (Bool(a), Bool(b)) => a.cmp(b),
        _ => match (a, b, real(a), real(b)) {
            (_, _, Some(a), Some(b)) => reals(a, b),
            (Int(_), _, _, Some(b)) if b.is_nan() => Less,
            (Int(a), _, _, Some(b)) => whole_and_real(*a, b),
            (_, Int(_), Some(a), _) if a.is_nan() => Greater,
            (_, Int(b), Some(a), _) => whole_and_real(*b, a).reverse(),
            _ if a.ty() == b.ty() => return Err(format!("{name} cannot compare {}", a.ty())),
            _ => {
                return Err(format!("{name} cannot compare {} with {}", a.ty(), b.ty()));
            }
        },
    })
}
/// Where the values are from low to high, without the ones that are missing, which come last.
pub fn places(name: &str, items: &Buffer) -> R<Vec<usize>> {
    let all: Vec<_> = items.iter().collect();
    let (mut there, missing): (Vec<_>, Vec<_>) =
        (0..all.len()).partition(|i| !matches!(all[*i], Missing));
    for &i in &there {
        order(name, &all[there[0]], &all[i])?;
    }
    there.sort_by(|a, b| order(name, &all[*a], &all[*b]).unwrap_or(Equal));
    there.extend(missing);
    Ok(there)
}
/// From the first to the last in a Thai dictionary.
fn sort_thai(items: &Buffer) -> R<Value> {
    let (there, missing): (Vec<_>, Vec<_>) = items.iter().partition(|x| !matches!(x, Missing));
    let texts = there.iter().map(|x| match x {
        Text(s) => Ok(s.as_str()),
        x => Err(x.unexpected("String")),
    });
    let texts = texts.collect::<R<Vec<_>>>()?;
    let places = thai::places(texts.into_iter());
    let mut all: Vec<_> = places.into_iter().map(|(_, i)| there[i].clone()).collect();
    all.extend(missing);
    Ok(Array(Rc::new(Buffer::from(all))))
}
/// From low to high. Missing values go to the end, as `arrange` puts them.
pub fn sort(args: &[Value]) -> R<Value> {
    if let [Array(items), Text(order)] = args
        && thai::wanted(order)?
    {
        return sort_thai(items);
    }
    let [Array(items)] = args else {
        return Err(misused("sort", args));
    };
    Ok(Array(Rc::new(match &**items {
        Buffer::Int(v) => {
            let mut v = v.clone();
            v.sort_unstable();
            Buffer::Int(v)
        }
        Buffer::Real(v) => {
            let mut v = v.clone();
            v.sort_by(|a, b| reals(*a, *b));
            Buffer::Real(v)
        }
        items => {
            let (mut there, missing): (Vec<_>, Vec<_>) =
                items.iter().partition(|x| !matches!(x, Missing));
            // An order for all of them exists when each has one with the first.
            for x in &there {
                order("sort", &there[0], x)?;
            }
            there.sort_by(|a, b| order("sort", a, b).unwrap_or(Equal));
            there.extend(missing);
            Buffer::from(there)
        }
    })))
}
pub fn max(args: &[Value]) -> R<Value> {
    last("max", args, Greater)
}
pub fn min(args: &[Value]) -> R<Value> {
    last("min", args, Less)
}
/// The value that is on this side of all others, the first one of equal ones. Not a number if
/// one of them is not, wherever it is.
fn last(name: &str, args: &[Value], side: Ordering) -> R<Value> {
    fn find(name: &str, side: Ordering, mut all: impl Iterator<Item = Value>) -> R<Value> {
        let first = all.next();
        let mut best = first.ok_or_else(|| format!("{name} of an empty Array"))?;
        order(name, &best, &best)?;
        let nan =
            |x: &Value| matches!(x, F64(x) if x.is_nan()) || matches!(x, F32(x) if x.is_nan());
        for x in all {
            let found = order(name, &x, &best)?;
            if nan(&x) || found == side && !nan(&best) {
                best = x
            }
        }
        Ok(best)
    }
    match args {
        [Array(items)] => {
            if let Buffer::Int(v) = &**items {
                let best = if side == Greater {
                    v.iter().max()
                } else {
                    v.iter().min()
                };
                if let Some(x) = best {
                    return Ok(Int(*x));
                }
            }
            find(name, side, items.iter())
        }
        [Int(a), Int(b)] => Ok(Int(if side == Greater {
            *a.max(b)
        } else {
            *a.min(b)
        })),
        [_, _, ..] if args.len() <= MOST => find(name, side, args.iter().cloned()),
        [x] => Err(format!(
            "{name} expects an Array or at least two values, got {}",
            x.ty()
        )),
        _ => Err(misused(name, args)),
    }
}
/// The names in a Dict, from a to z.
pub fn keys(args: &[Value]) -> R<Value> {
    let [all @ Value::Dict(_)] = args else {
        return Err(misused("keys", args));
    };
    let names = all.parts().into_iter().flatten();
    let names: Vec<_> = names.map(|(k, _)| Text(k.into())).collect();
    Ok(Array(Rc::new(names.into())))
}
/// The values in a Dict, in the order of their names.
pub fn values(args: &[Value]) -> R<Value> {
    let [all @ Value::Dict(_)] = args else {
        return Err(misused("values", args));
    };
    let all = all.parts().into_iter().flatten();
    let all: Vec<_> = all.map(|(_, x)| x.clone()).collect();
    Ok(Array(Rc::new(all.into())))
}
/// One line from the keyboard, or from what the program reads instead.
pub fn input(args: &[Value]) -> R<Value> {
    let question = match args {
        [] => "",
        [Text(question)] => question,
        _ => return Err(misused("input", args)),
    };
    ask(question).map_err(|e| format!("input: {e}"))?;
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(0) => {
            // What comes next gets a line of its own.
            if !question.is_empty() {
                ask("\n").map_err(|e| format!("input: {e}"))?
            }
            Err("input: there is nothing more to read".into())
        }
        Ok(_) => {
            let line = line.strip_suffix('\n').unwrap_or(&line);
            Ok(Text(line.strip_suffix('\r').unwrap_or(line).into()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
            Err("input: expected UTF-8 text".into())
        }
        Err(e) => Err(format!("input: {e}")),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whole_numbers_and_decimals_have_one_order() {
        let big = 1i64 << 53;
        let all = [
            F64(f64::NEG_INFINITY),
            Int(i64::MIN),
            F64(-1.5),
            Int(-1),
            F64(-0.5),
            Int(0),
            F64(0.5),
            Int(1),
            F64(1.5),
            F64(big as f64),
            Int(big + 1),
            F64(big as f64 + 2.),
            Int(i64::MAX),
            F64(9223372036854775808.),
            F64(f64::INFINITY),
            F64(f64::NAN),
        ];
        for (i, a) in all.iter().enumerate() {
            for (j, b) in all.iter().enumerate() {
                assert_eq!(order("sort", a, b), Ok(i.cmp(&j)), "{a} {b}")
            }
        }
        let turned = Buffer::from(all.iter().rev().cloned().collect::<Vec<_>>());
        let sorted = sort(&[Array(Rc::new(turned))]).unwrap();
        assert_eq!(
            sorted.to_string(),
            Array(Rc::new(all.to_vec().into())).to_string()
        );
    }
}
