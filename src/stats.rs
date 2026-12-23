// R-inspired statistics over Tai's existing numeric vectors.
use super::*;
use Value::{Array, F64, Int, Object};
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
    Object(Rc::new((
        "Dict".into(),
        fields.into_iter().map(|(k, v)| (k.into(), v)).collect(),
    )))
}
fn number(a: &Buffer, i: usize) -> R<f64> {
    number_at(a, i, i)
}
fn number_at(a: &Buffer, source: usize, i: usize) -> R<f64> {
    let x = match a {
        Buffer::Int(v) => v[source] as f64,
        Buffer::Real(v) => v[source],
        Buffer::Categories(_, _) => return Err(format!("expected number at index {i}")),
        Buffer::Mixed(v) => v[source]
            .num()
            .map_err(|_| format!("expected number at index {i}"))?,
    };
    finite(x).map_err(|_| format!("non-finite number at index {i}"))
}
// Neumaier compensation keeps small residuals when magnitudes differ.
#[derive(Default)]
struct Total(f64, f64);
impl Total {
    fn add(&mut self, x: f64) {
        let sum = self.0 + x;
        self.1 += if self.0.abs() >= x.abs() {
            (self.0 - sum) + x
        } else {
            (x - sum) + self.0
        };
        self.0 = sum;
    }
    fn value(self) -> R<f64> {
        finite(self.0 + self.1)
    }
}
fn average(a: &Buffer) -> R<f64> {
    average_indices(a, 0..a.len())
}
pub fn mean_column(df: &Frame, key: &str) -> R<Value> {
    Ok(F64(average_indices(df.col(key)?, df.indices())?))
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
    for i in 0..a.len() {
        let d = number(a, i)? - m;
        ss.add(d * d);
        error.add(d);
    }
    let n = a.len() as f64;
    finite((ss.value()? - error.value()?.powi(2) / n).max(0.) / (n - 1.))
}
// Type 7 interpolation. The input is never reordered.
fn percentile(values: &mut [f64], p: f64) -> f64 {
    let h = p * (values.len() - 1) as f64;
    let lo = h.floor() as usize;
    let w = h - lo as f64;
    let (_, left, right) = values.select_nth_unstable_by(lo, f64::total_cmp);
    if w == 0. {
        return *left;
    }
    let next = right.iter().copied().min_by(f64::total_cmp).unwrap();
    *left * (1. - w) + next * w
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
    let (mut dx, mut dy) = (Total::default(), Total::default());
    for i in 0..x.len() {
        dx.add(number(x, i)? - ox);
        dy.add(number(y, i)? - oy);
    }
    let (mx, my) = (dx.value()? / x.len() as f64, dy.value()? / x.len() as f64);
    let (mut xx, mut xy, mut yy) = (Total::default(), Total::default(), Total::default());
    for i in 0..x.len() {
        let a = (number(x, i)? - ox) - mx;
        let b = (number(y, i)? - oy) - my;
        xx.add(a * a);
        xy.add(a * b);
        if name == "cor" {
            yy.add(b * b)
        }
    }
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
        ("predict", [Object(model), x]) if model.0.as_ref() == "Dict" => {
            let field = |key: &str| {
                model
                    .1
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
            Ok(vector(
                (0..a.len())
                    .map(|i| finite((number(a, i)? - m) / sd))
                    .collect::<R<_>>()?,
            ))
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
            let mut values = (0..a.len()).map(|i| number(a, i)).collect::<R<Vec<_>>>()?;
            let mut q = |p| F64(percentile(&mut values, p));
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
