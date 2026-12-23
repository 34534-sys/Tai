use super::*;
use Value::{Array, Bool, F32, F64, Int};
// Existing user declarations take precedence over these training helpers.
pub const TRAINING: &[&str] = &[
    "step",
    "parameter",
    "backward",
    "grad",
    "update",
    "zero_grad",
    "detach",
    "mse",
    "tensor_sum",
    "tensor_mean",
];
pub const BUILTINS: &[&str] = &[
    "f32",
    "f64",
    "sqrt",
    "sin",
    "cos",
    "exp",
    "log",
    "abs",
    "pow",
    "random",
    "seed",
    "clock_ms",
    "tensor",
    "tensor_fill",
    "tensor_at",
    "shape",
    "reshape",
    "flatten",
    "transpose",
    "relu",
    "matrix",
    "matmul",
    "workers",
    "set_workers",
    "cpu_count",
    "at",
    "dot",
    "vadd",
    "zeros",
    "fill",
    "sum",
];
#[derive(PartialEq)]
pub struct Matrix {
    pub rows: usize,
    pub cols: usize,
    data: Vec<f32>,
}
impl Value {
    pub(super) fn num(&self) -> R<f64> {
        match self {
            Int(x) => Ok(*x as f64),
            F32(x) => Ok(*x as f64),
            F64(x) => Ok(*x),
            Value::Missing => Err("missing value (NA), use fill_na or drop_na first".into()),
            _ => Err(self.unexpected("number")),
        }
    }
}
pub fn binary(a: &Value, op: &str, b: &Value) -> R<Value> {
    let wide = matches!(a, F64(_)) || matches!(b, F64(_));
    if !a.is_number() || !b.is_number() {
        // Values of different kinds are never equal, whichever side holds the Float.
        return match op {
            "==" => Ok(Bool(false)),
            "!=" => Ok(Bool(true)),
            _ => Err(Value::wrong_operand(op, a, b)),
        };
    }
    let (x, y) = (a.num()?, b.num()?);
    let z = match op.as_bytes() {
        b"==" => return Ok(Bool(x == y)),
        b"!=" => return Ok(Bool(x != y)),
        b"<" => return Ok(Bool(x < y)),
        b">" => return Ok(Bool(x > y)),
        b"<=" => return Ok(Bool(x <= y)),
        b">=" => return Ok(Bool(x >= y)),
        b"/" | b"%" if y == 0. => return Err("division by zero".into()),
        b"+" => x + y,
        b"-" => x - y,
        b"*" => x * y,
        b"/" => x / y,
        b"%" => x % y,
        _ => return Err("invalid numeric operator".into()),
    };
    Ok(if wide { F64(z) } else { F32(z as f32) })
}
fn numeric_pairs(n: &str, pairs: impl Iterator<Item = (f64, f64)>) -> R<Value> {
    if n == "dot" {
        Ok(F64(pairs.map(|(x, y)| x * y).sum::<f64>() + 0.))
    } else {
        Ok(Array(Rc::new(Buffer::Real(
            pairs.map(|(x, y)| x + y).collect(),
        ))))
    }
}
impl Matrix {
    fn new(rows: i64, cols: i64, x: f32) -> R<Self> {
        let n = rows
            .checked_mul(cols)
            .filter(|&n| rows > 0 && cols > 0 && n <= 67108864)
            .ok_or("matrix needs 1..67108864 elements and positive dimensions")?;
        Ok(Self {
            rows: rows as usize,
            cols: cols as usize,
            data: vec![x; n as usize],
        })
    }
    fn value(self) -> Value {
        Value::Matrix(Rc::new(self))
    }
    fn mul(&self, b: &Self, requested: usize) -> R<Self> {
        if self.cols != b.rows {
            return Err("matmul shape mismatch".into());
        }
        let mut out = Self::new(self.rows as i64, b.cols as i64, 0.)?;
        product(
            &self.data,
            &b.data,
            &mut out.data,
            self.cols,
            b.cols,
            requested,
        );
        Ok(out)
    }
}
pub(super) fn product(a: &[f32], b: &[f32], out: &mut [f32], k: usize, n: usize, requested: usize) {
    // The safe entry point enforces every dimension used by the SIMD kernel.
    assert!(k > 0 && n > 0 && a.len().is_multiple_of(k));
    assert_eq!(k.checked_mul(n), Some(b.len()));
    assert_eq!((a.len() / k).checked_mul(n), Some(out.len()));
    let work = a.len().saturating_mul(n);
    let workers = if requested != 0 {
        parallel::limit(requested)
    } else {
        match work {
            0..2_000_000 => 1,
            2_000_000..8_000_000 => parallel::limit(4),
            _ => parallel::limit(0),
        }
    };
    #[cfg(target_arch = "aarch64")]
    let mut unit = n;
    #[cfg(not(target_arch = "aarch64"))]
    let unit = n;
    #[cfg(target_arch = "aarch64")]
    let neon = (a.len() / k).is_multiple_of(4)
        && n.is_multiple_of(16)
        && std::arch::is_aarch64_feature_detected!("neon");
    #[cfg(target_arch = "aarch64")]
    if neon {
        unit *= 4
    }
    parallel::chunks(out, unit, workers, |offset, dst| {
        let start = offset / n * k;
        let end = start + dst.len() / n * k;
        let src = &a[start..end];
        #[cfg(target_arch = "aarch64")]
        if neon {
            // SAFETY: each chunk is a multiple of four whole rows and columns
            // divide into 16-element tiles. Both inputs are immutable.
            unsafe { tiled(src, b, dst, k, n) }
            return;
        }
        for (a, c) in src.chunks_exact(k).zip(dst.chunks_exact_mut(n)) {
            for (&x, row) in a.iter().zip(b.chunks_exact(n)) {
                for (z, y) in c.iter_mut().zip(row) {
                    *z += x * y
                }
            }
        }
    });
}
impl Vm {
    pub fn builtin(&mut self, n: &str, v: &[Value]) -> R<Value> {
        use Value::Matrix as M;
        if TRAINING.contains(&n) || v.iter().any(|x| matches!(x, Value::Tracked(_))) {
            return autograd::call(n, v, self.workers);
        }
        if matches!(
            n,
            "tensor"
                | "tensor_fill"
                | "tensor_at"
                | "shape"
                | "reshape"
                | "flatten"
                | "transpose"
                | "relu"
        ) || (matches!(n, "sum" | "matmul") && matches!(v.first(), Some(Value::Tensor(_))))
        {
            return tensor::call(n, v, self.workers);
        }
        match (n, v) {
            ("f32", [a]) => Ok(F32(a.num()? as f32)),
            ("f64", [a]) => Ok(F64(a.num()?)),
            ("sqrt" | "sin" | "cos" | "exp" | "log" | "abs", [a]) => {
                let x = a.num()?;
                Ok(F64(match n {
                    "sqrt" => x.sqrt(),
                    "sin" => x.sin(),
                    "cos" => x.cos(),
                    "exp" => x.exp(),
                    "log" => x.ln(),
                    _ => x.abs(),
                }))
            }
            ("pow", [a, b]) => Ok(F64(a.num()?.powf(b.num()?))),
            ("seed", [Int(x)]) => {
                self.rng = *x as u64;
                Ok(Value::Unit)
            }
            ("random", []) => {
                // SplitMix64 for reproducible simulations
                self.rng = self.rng.wrapping_add(0x9e3779b97f4a7c15);
                let mut z = self.rng;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
                Ok(F64(((z ^ (z >> 31)) >> 11) as f64 / 9007199254740992.))
            }
            ("clock_ms", []) => Ok(F64(self
                .start
                .get_or_insert_with(std::time::Instant::now)
                .elapsed()
                .as_secs_f64()
                * 1000.)),
            ("zeros", [Int(r), Int(c)]) => Ok(Matrix::new(*r, *c, 0.)?.value()),
            ("fill", [Int(r), Int(c), x]) => Ok(Matrix::new(*r, *c, x.num()? as f32)?.value()),
            ("matrix", [Array(rows)]) => {
                let Some(Array(first)) = rows.get(0) else {
                    return Err("expected nested array".into());
                };
                let mut m = Matrix::new(rows.len() as i64, first.len() as i64, 0.)?;
                for (row, dst) in rows.iter().zip(m.data.chunks_exact_mut(m.cols)) {
                    let Array(row) = row else {
                        return Err("expected row".into());
                    };
                    if row.len() != dst.len() {
                        return Err("ragged matrix".into());
                    }
                    for (x, y) in row.iter().zip(dst) {
                        *y = x.num()? as f32
                    }
                }
                Ok(m.value())
            }
            ("at", [M(a), Int(i), Int(j)]) => {
                let (i, j) = (*i as usize, *j as usize);
                if i >= a.rows || j >= a.cols {
                    return Err("index out of bounds".into());
                }
                Ok(F32(a.data[i * a.cols + j]))
            }
            ("workers", []) => Ok(Int(parallel::limit(self.workers) as i64)),
            ("cpu_count", []) => Ok(Int(parallel::available() as i64)),
            ("set_workers", [Int(x)]) => {
                if *x < 0 || *x as usize > parallel::available() {
                    return Err("workers must be 0..cpu_count()".into());
                }
                self.workers = *x as usize;
                Ok(Value::Unit)
            }
            ("matmul", [M(a), M(b)]) => Ok(a.mul(b, self.workers)?.value()),
            ("sum", [M(a)]) => Ok(F64(a.data.iter().map(|&x| x as f64).sum())),
            ("sum", [Array(a)]) => Ok(F64(a.sum()?)),
            ("dot" | "vadd", [Array(a), Array(b)]) => {
                if a.len() != b.len() {
                    return Err("vector length mismatch".into());
                }
                // Dispatch once per vector, keeping the inner loop on primitive lanes.
                match (a.as_ref(), b.as_ref()) {
                    (Buffer::Int(x), Buffer::Int(y)) => {
                        return numeric_pairs(
                            n,
                            x.iter().map(|&i| i as f64).zip(y.iter().map(|&i| i as f64)),
                        );
                    }
                    (Buffer::Real(x), Buffer::Real(y)) => {
                        return numeric_pairs(n, x.iter().copied().zip(y.iter().copied()));
                    }
                    _ => (),
                }
                let pairs = a.iter().zip(b.iter());
                if n == "dot" {
                    Ok(F64(pairs
                        .map(|(x, y)| Ok(x.num()? * y.num()?))
                        .sum::<R<f64>>()?))
                } else {
                    Ok(Array(Rc::new(super::Buffer::Real(
                        pairs
                            .map(|(x, y)| Ok(x.num()? + y.num()?))
                            .collect::<R<_>>()?,
                    ))))
                }
            }
            _ => Err(format!("invalid arguments to {n}")),
        }
    }
}

// Four output rows by sixteen columns stay in registers over the shared dimension.
// mul validates inner dimensions and allocates an independent result.
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn tiled(a: &[f32], b: &[f32], c: &mut [f32], inner: usize, n: usize) {
    use std::arch::aarch64::*;
    for i in (0..c.len() / n).step_by(4) {
        for j in (0..n).step_by(16) {
            let mut acc = [[vdupq_n_f32(0.); 4]; 4];
            for k in 0..inner {
                // SAFETY: k < inner and j..j+16 lies in the row. Each A row contains k.
                unsafe {
                    let p = b.as_ptr().add(k * n + j);
                    let v = [
                        vld1q_f32(p),
                        vld1q_f32(p.add(4)),
                        vld1q_f32(p.add(8)),
                        vld1q_f32(p.add(12)),
                    ];
                    // Explicit unrolling also keeps the tile in registers under opt-level s.
                    macro_rules! row {
                        ($r:literal) => {{
                            let x = *a.get_unchecked((i + $r) * inner + k);
                            let z = &mut acc[$r];
                            z[0] = vfmaq_n_f32(z[0], v[0], x);
                            z[1] = vfmaq_n_f32(z[1], v[1], x);
                            z[2] = vfmaq_n_f32(z[2], v[2], x);
                            z[3] = vfmaq_n_f32(z[3], v[3], x);
                        }};
                    }
                    row!(0);
                    row!(1);
                    row!(2);
                    row!(3);
                }
            }
            for (r, row) in acc.iter().enumerate() {
                for (q, &z) in row.iter().enumerate() {
                    // SAFETY: i+r < c.rows and j+4*q..j+4*q+4 fits c.cols.
                    unsafe { vst1q_f32(c.as_mut_ptr().add((i + r) * n + j + 4 * q), z) }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rectangular_products() {
        for (m, k, n) in [(8, 7, 32), (5, 9, 17), (4, 1, 16), (12, 33, 48)] {
            let mut a = Matrix::new(m, k, 0.).unwrap();
            let mut b = Matrix::new(k, n, 0.).unwrap();
            for (i, x) in a.data.iter_mut().enumerate() {
                *x = (i % 13) as f32 - 5.
            }
            for (i, x) in b.data.iter_mut().enumerate() {
                *x = (i % 7) as f32 - 2.
            }
            let c = a.mul(&b, 1).unwrap();
            assert_eq!(c.data, a.mul(&b, 4).unwrap().data);
            for r in 0..a.rows {
                for j in 0..b.cols {
                    let expected: f32 = (0..a.cols)
                        .map(|i| a.data[r * a.cols + i] * b.data[i * b.cols + j])
                        .sum();
                    assert_eq!(c.data[r * b.cols + j], expected);
                }
            }
        }
    }
}
#[cfg(test)]
mod partition_tests {
    use super::*;
    #[test]
    fn compare_every_cell() {
        for (m, k, n) in [
            (4, 1, 16),
            (12, 31, 48),
            (28, 65, 80),
            (61, 37, 19),
            (99, 1, 32),
            (128, 128, 128),
            (132, 7, 16),
            (1, 500, 1),
        ] {
            let mut a = Matrix::new(m, k, 0.).unwrap();
            let mut b = Matrix::new(k, n, 0.).unwrap();
            for (i, v) in a.data.iter_mut().enumerate() {
                *v = ((i * 17 % 53) as f32 - 23.) / 13.
            }
            for (i, v) in b.data.iter_mut().enumerate() {
                *v = ((i * 23 % 47) as f32 - 22.) / 17.
            }
            let reference = a.mul(&b, 1).unwrap();
            for workers in [0, 2, 3, 4, 8, 10] {
                let c = a.mul(&b, workers).unwrap();
                assert_eq!(reference.data, c.data);
            }
        }
    }
}
