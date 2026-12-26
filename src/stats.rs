// R-inspired statistics over Tai's existing numeric vectors.
use super::*;
use Value::{Array, Dict, F64, Int};
use std::mem::MaybeUninit;
pub fn signature(name: &str) -> Option<(&'static [&'static str], &'static str)> {
    Some(match name {
        "mean" | "median" | "sd" | "variance" => (&["Array"], "Float64"),
        "summary" => (&["Array"], "Dict"),
        "zscore" => (&["Array"], "Array<Float64>"),
        "quantile" => (&["Array", "number"], "Float64"),
        "cor" => (&["Array", "Array"], "Float64"),
        "lm" => (&["Array", "Array"], "Dict"),
        "predict" => (&["Dict", "number"], "Float64"),
        "column" => (&["Array", "String"], "Array<Float64>"),
        _ => return None,
    })
}
fn finite(x: f64) -> R<f64> {
    if x.is_finite() {
        Ok(x)
    } else {
        Err("expected finite number".into())
    }
}
fn vector(v: Vec<f64>) -> Value {
    Array(Rc::new(Buffer::Real(v)))
}
fn dict<const N: usize>(fields: [(&str, Value); N]) -> Value {
    let fields = fields.into_iter().map(|(k, v)| (k.into(), v));
    Dict(Rc::new(fields.collect()))
}
fn number(a: &Buffer, i: usize) -> R<f64> {
    number_at(a, i, i)
}
/// Passes on the numbers of arrays with the same length, a few hundred at a time. The first
/// value that is not a finite number is the error.
fn blocks<const N: usize>(all: [&Buffer; N], mut take: impl FnMut([&[f64]; N])) -> R<()> {
    const MOST: usize = 256;
    let len = all[0].len();
    // Most arrays are short, and writing zeros everywhere would take longer than the rest.
    let mut room = [[MaybeUninit::<f64>::uninit(); MOST]; N];
    for from in (0..len).step_by(MOST) {
        let places = from..len.min(from + MOST);
        let mut good = true;
        for (a, room) in all.iter().zip(&mut room) {
            match a {
                Buffer::Real(v) => {
                    let all_finite = |all: bool, x: &f64| all & x.is_finite();
                    good &= v[places.clone()].iter().fold(true, all_finite)
                }
                Buffer::Int(v) => {
                    for (to, x) in room.iter_mut().zip(&v[places.clone()]) {
                        to.write(*x as f64);
                    }
                }
                _ => {
                    for (to, i) in room.iter_mut().zip(places.clone()) {
                        let x = number(a, i);
                        good &= x.is_ok();
                        to.write(x.unwrap_or(0.));
                    }
                }
            }
        }
        if !good {
            for i in places.clone() {
                all.iter().try_for_each(|a| number(a, i).map(drop))?
            }
        }
        take(std::array::from_fn(|k| match all[k] {
            Buffer::Real(v) => &v[places.clone()],
            _ => {
                let room = &room[k][..places.len()];
                // SAFETY: all of these were written just now.
                unsafe { std::slice::from_raw_parts(room.as_ptr().cast(), room.len()) }
            }
        }))
    }
    Ok(())
}
fn number_at(a: &Buffer, source: usize, i: usize) -> R<f64> {
    let x = match a {
        Buffer::Int(v) => v[source] as f64,
        Buffer::Real(v) => v[source],
        _ if a.lacks(source) => {
            return Err(format!(
                "the value at index {i} is missing, use fill_na or drop_na first"
            ));
        }
        _ => a
            .get(source)
            .unwrap()
            .num()
            .map_err(|_| format!("expected number at index {i}"))?,
    };
    finite(x).map_err(|_| format!("non-finite number at index {i}"))
}
// Compensation keeps small residuals when magnitudes differ.
#[derive(Clone, Copy, Default)]
struct Total(f64, f64);
impl Total {
    #[inline(always)]
    fn add(&mut self, x: f64) {
        let sum = self.0 + x;
        // What rounding lost, exactly (Knuth). This needs no comparison.
        let added = sum - self.0;
        self.1 += (self.0 - (sum - added)) + (x - added);
        self.0 = sum;
    }
    fn value(self) -> R<f64> {
        finite(self.0 + self.1)
    }
}
fn average(a: &Buffer) -> R<f64> {
    if a.len() == 0 {
        return Err("expected non-empty numeric array".into());
    }
    let mut total = Total::default();
    blocks([a], |[a]| a.iter().for_each(|x| total.add(*x)))?;
    Ok(total.value()? / a.len() as f64)
}
pub fn mean_column(df: &Frame, key: &str) -> R<Value> {
    let c = df.col(key)?;
    Ok(F64(match df.rows {
        None => average(c)?,
        Some(_) => average_indices(c, df.indices())?,
    }))
}
fn average_indices(a: &Buffer, indices: impl ExactSizeIterator<Item = usize>) -> R<f64> {
    let len = indices.len();
    if len == 0 {
        return Err("expected non-empty numeric array".into());
    }
    let mut total = Total::default();
    for (i, source) in indices.enumerate() {
        total.add(number_at(a, source, i)?)
    }
    Ok(total.value()? / len as f64)
}
fn variance(a: &Buffer, m: f64) -> R<f64> {
    if a.len() < 2 {
        return Err("sample requires at least two values".into());
    }
    let mut ss = Total::default();
    let mut error = Total::default();
    blocks([a], |[a]| {
        for x in a {
            let d = x - m;
            ss.add(d * d);
            error.add(d);
        }
    })?;
    let n = a.len() as f64;
    finite((ss.value()? - error.value()?.powi(2) / n).max(0.) / (n - 1.))
}
/// Finds quantiles, from the lowest to the highest one, in a copy of the numbers.
struct Quantiles {
    /// Whole numbers in the same order as the decimals: they are compared faster.
    keys: Vec<i64>,
    /// Those before this one are not above the others.
    from: usize,
}
impl Quantiles {
    fn new(a: &Buffer) -> R<Self> {
        let mut keys = Vec::with_capacity(a.len());
        blocks([a], |[a]| {
            keys.extend(a.iter().map(|x| Self::swap(x.to_bits() as i64)))
        })?;
        Ok(Self { keys, from: 0 })
    }
    /// From the bits of a decimal to its key and back, in the order of `f64::total_cmp`.
    fn swap(x: i64) -> i64 {
        x ^ ((x >> 63) as u64 >> 1) as i64
    }
    // Type 7 interpolation. The input is never reordered.
    fn next(&mut self, p: f64) -> Value {
        let h = p * (self.keys.len() - 1) as f64;
        let lo = h.floor() as usize;
        let w = h - lo as f64;
        let number = |x: i64| f64::from_bits(Self::swap(x) as u64);
        let (_, left, right) = self.keys[self.from..].select_nth_unstable(lo - self.from);
        self.from = lo;
        let left = number(*left);
        if w == 0. {
            return F64(left);
        }
        F64(left * (1. - w) + number(*right.iter().min().unwrap()) * w)
    }
}
fn pair(name: &str, x: &Buffer, y: &Buffer) -> R<Value> {
    if x.len() != y.len() {
        return Err("x and y lengths differ".into());
    }
    if x.len() < 2 {
        return Err("expected at least two pairs".into());
    }
    // Center relative to an observed pair before accumulating small changes.
    let (ox, oy) = (number(x, 0)?, number(y, 0)?);
    let mut all = [Total::default(); 2];
    blocks([x, y], |[x, y]| {
        // The sums stay in registers this way.
        let [mut dx, mut dy] = all;
        for (x, y) in x.iter().zip(y) {
            dx.add(x - ox);
            dy.add(y - oy);
        }
        all = [dx, dy]
    })?;
    let [dx, dy] = all;
    let (mx, my) = (dx.value()? / x.len() as f64, dy.value()? / x.len() as f64);
    let mut all = [Total::default(); 3];
    blocks([x, y], |[x, y]| {
        let [mut xx, mut xy, mut yy] = all;
        for (x, y) in x.iter().zip(y) {
            let (a, b) = ((x - ox) - mx, (y - oy) - my);
            xx.add(a * a);
            xy.add(a * b);
            yy.add(b * b)
        }
        all = [xx, xy, yy]
    })?;
    let [xx, xy, yy] = all;
    let (xx, xy) = (xx.value()?, xy.value()?);
    if xx == 0. {
        return Err("x must vary".into());
    }
    if name == "cor" {
        let yy = yy.value()?;
        if yy == 0. {
            return Err("y must vary".into());
        }
        return Ok(F64(finite(xy / xx.sqrt() / yy.sqrt())?.clamp(-1., 1.)));
    }
    let slope = finite(xy / xx)?;
    Ok(dict([
        (
            "intercept",
            F64(finite((-slope).mul_add(ox, oy) + (-slope).mul_add(mx, my))?),
        ),
        ("slope", F64(slope)),
        ("n", Int(x.len() as i64)),
    ]))
}
fn column(rows: &Buffer, key: &str) -> R<Value> {
    let Some(Array(header)) = rows.get(0) else {
        return Err("column expects CSV header".into());
    };
    let mut found = None;
    for (i, item) in header.iter().enumerate() {
        if matches!(item,Value::String(s) if s.as_str()==key) && found.replace(i).is_some() {
            return Err(format!("duplicate column '{key}'"));
        }
    }
    let index = found.ok_or_else(|| format!("missing column '{key}'"))?;
    let mut out = Vec::with_capacity(rows.len() - 1);
    for i in 1..rows.len() {
        let Some(Array(row)) = rows.get(i) else {
            return Err(format!("expected row at record {}", i + 1));
        };
        if row.len() != header.len() {
            return Err(format!("wrong field count at record {}", i + 1));
        }
        let value = match row.get(index) {
            Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
            Some(v) => v.num().ok(),
            None => None,
        };
        out.push(
            value
                .filter(|x| x.is_finite())
                .ok_or_else(|| format!("invalid number in '{key}' at record {}", i + 1))?,
        );
    }
    Ok(vector(out))
}
pub fn call(name: &str, args: &[Value]) -> R<Value> {
    match (name, args) {
        ("column", [Array(rows), Value::String(key)]) => column(rows, key),
        ("lm" | "cor", [Array(x), Array(y)]) => pair(name, x, y),
        ("predict", [Dict(model), x]) => {
            let field = |key: &str| {
                model
                    .get(key)
                    .ok_or_else(|| format!("missing model field '{key}'"))?
                    .num()
            };
            Ok(F64(finite(
                field("slope")?.mul_add(x.num()?, field("intercept")?),
            )?))
        }
        ("mean", [Array(a)]) => Ok(F64(average(a)?)),
        ("variance" | "sd" | "zscore", [Array(a)]) => {
            let m = average(a)?;
            let v = variance(a, m)?;
            if name == "variance" {
                return Ok(F64(v));
            }
            let sd = v.sqrt();
            if name == "sd" {
                return Ok(F64(sd));
            }
            if sd == 0. {
                return Err("zscore requires varying data".into());
            }
            let mut out = Vec::with_capacity(a.len());
            blocks([a], |[a]| out.extend(a.iter().map(|x| (x - m) / sd)))?;
            out.iter().try_for_each(|x| finite(*x).map(drop))?;
            Ok(vector(out))
        }
        ("median" | "summary", [Array(a)]) | ("quantile", [Array(a), _]) => {
            if a.len() == 0 {
                return Err("expected non-empty numeric array".into());
            }
            let p = if name == "quantile" {
                args[1].num()?
            } else {
                0.5
            };
            if !(0.0..=1.0).contains(&p) {
                return Err("probability must be between 0 and 1".into());
            }
            let mut quantiles = Quantiles::new(a)?;
            let mut q = |p| quantiles.next(p);
            if name != "summary" {
                return Ok(q(p));
            }
            Ok(dict([
                ("min", q(0.)),
                ("q1", q(0.25)),
                ("median", q(0.5)),
                ("mean", F64(average(a)?)),
                ("q3", q(0.75)),
                ("max", q(1.)),
            ]))
        }
        _ => Err(format!("invalid arguments to {name}")),
    }
}
