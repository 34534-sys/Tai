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
/// SplitMix64, for simulations that can be repeated.
pub fn random(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((z ^ (z >> 31)) >> 11) as f64 / 9007199254740992.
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
        Ok(Self {
            data: vec![x; Self::size(rows, cols)?],
            rows: rows as usize,
            cols: cols as usize,
        })
    }
    fn size(rows: i64, cols: i64) -> R<usize> {
        Ok(rows
            .checked_mul(cols)
            .filter(|&n| rows > 0 && cols > 0 && n <= 67108864)
            .ok_or("matrix needs 1..67108864 elements and positive dimensions")?
            as usize)
    }
    fn value(self) -> Value {
        Value::Matrix(Rc::new(self))
    }
    fn mul(&self, b: &Self, requested: usize) -> R<Self> {
        if self.cols != b.rows {
            return Err("matmul shape mismatch".into());
        }
        Self::size(self.rows as i64, b.cols as i64)?;
        Ok(Self {
            rows: self.rows,
            cols: b.cols,
            data: product(&self.data, &b.data, self.cols, b.cols, requested),
        })
    }
}
/// Rows of `k` values times `k` rows of `n` values.
pub(super) fn product(a: &[f32], b: &[f32], k: usize, n: usize, requested: usize) -> Vec<f32> {
    // The safe entry point enforces every dimension used by the kernel.
    assert!(k > 0 && n > 0 && a.len().is_multiple_of(k));
    assert_eq!(k.checked_mul(n), Some(b.len()));
    let len = (a.len() / k).checked_mul(n).expect("size of a product");
    if k == 1 {
        return tensor::outer(a, b, requested);
    }
    let work = a.len().saturating_mul(n);
    #[cfg(target_os = "macos")]
    if requested == 0
        && (work >= tensor::LARGE || (n == 1 && work >= tensor::LARGE / 8))
        && let Some(out) = tensor::accelerate(a, b, k, n, metal::Transpose::None)
    {
        return out;
    }
    let workers = if requested != 0 {
        parallel::limit(requested)
    } else {
        match work {
            0..8_000_000 => 1,
            8_000_000..32_000_000 => parallel::limit(4),
            _ => parallel::limit(0),
        }
    };
    // Every value is added up in the same order, however many rows are together.
    let mut out = vec![0.; len];
    parallel::chunks(&mut out, kernel::ROWS * n, workers, |offset, dst| {
        let start = offset / n * k;
        let rows = &a[start..start + dst.len() / n * k];
        kernel::multiply(rows, b, dst, k, n)
    });
    out
}
/// Products on one processor core. The compiler turns the loops with a fixed count into
/// vector instructions, so there is one source for all kinds of processors.
mod kernel {
    /// The values that stay in registers on the way along the shared dimension.
    pub const ROWS: usize = 4;
    const COLS: usize = 16;
    pub fn multiply(a: &[f32], b: &[f32], out: &mut [f32], k: usize, n: usize) {
        #[cfg(target_arch = "x86_64")]
        {
            #[target_feature(enable = "avx2,fma")]
            fn wide(a: &[f32], b: &[f32], out: &mut [f32], k: usize, n: usize) {
                choose::<true>(a, b, out, k, n)
            }
            if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
                // SAFETY: the processor has both.
                return unsafe { wide(a, b, out, k, n) };
            }
        }
        choose::<{ cfg!(target_arch = "aarch64") }>(a, b, out, k, n)
    }
    #[inline(always)]
    fn choose<const FUSED: bool>(a: &[f32], b: &[f32], out: &mut [f32], k: usize, n: usize) {
        let rows = out.len() / n;
        assert!(a.len() == rows * k && b.len() == k * n && out.len() == rows * n);
        if n == 1 {
            column::<FUSED>(a, b, out)
        } else if k <= 2 || rows <= 2 {
            simple::<FUSED>(a, b, out, k, n)
        } else {
            tiles::<FUSED>(a, b, out, k, n)
        }
    }
    /// `z + x * y`, rounded once where the processor can do that.
    #[inline(always)]
    fn add<const FUSED: bool>(z: f32, x: f32, y: f32) -> f32 {
        if FUSED { x.mul_add(y, z) } else { z + x * y }
    }
    #[inline(always)]
    fn simple<const FUSED: bool>(a: &[f32], b: &[f32], out: &mut [f32], k: usize, n: usize) {
        for (a, out) in a.chunks_exact(k).zip(out.chunks_exact_mut(n)) {
            for (&x, row) in a.iter().zip(b.chunks_exact(n)) {
                for (z, &y) in out.iter_mut().zip(row) {
                    *z = add::<FUSED>(*z, y, x)
                }
            }
        }
    }
    /// One column: some rows at a time, because adding in order is slow for one alone.
    #[inline(always)]
    fn column<const FUSED: bool>(a: &[f32], b: &[f32], out: &mut [f32]) {
        const ROWS: usize = 8;
        let k = b.len();
        for (rows, out) in a.chunks(ROWS * k).zip(out.chunks_mut(ROWS)) {
            // The last row fills up, and what comes of it is not used.
            let last = out.len() - 1;
            let rows: [_; ROWS] = std::array::from_fn(|r| &rows[r.min(last) * k..][..k]);
            let mut sums = [0.; ROWS];
            for (i, &x) in b.iter().enumerate() {
                for r in 0..ROWS {
                    sums[r] = add::<FUSED>(sums[r], rows[r][i], x)
                }
            }
            out.copy_from_slice(&sums[..=last])
        }
    }
    #[inline(always)]
    fn tiles<const FUSED: bool>(a: &[f32], b: &[f32], out: &mut [f32], k: usize, n: usize) {
        let mut panel: Vec<[f32; COLS]> = vec![];
        for from in (0..n).step_by(COLS) {
            let width = (n - from).min(COLS);
            // Values that are far apart in memory are put together first. Those of a
            // narrow panel need more beside them, whose products are not used.
            let pack = width < COLS || (n > 64 && out.len() >= 16 * n);
            if pack {
                panel.resize(k, [0.; COLS]);
                for (to, row) in panel.iter_mut().zip(b.chunks_exact(n)) {
                    match row[from..].first_chunk() {
                        Some(all) => *to = *all,
                        None => to[..width].copy_from_slice(&row[from..]),
                    }
                }
            }
            let (start, stride) = if pack {
                (panel.as_ptr().cast(), COLS)
            } else {
                (b[from..].as_ptr(), n)
            };
            for (rows, out) in a.chunks(ROWS * k).zip(out.chunks_mut(ROWS * n)) {
                let last = rows.len() / k - 1;
                let rows = std::array::from_fn(|r| &rows[r.min(last) * k..][..k]);
                // SAFETY: there are `k` whole rows of the panel, or of `b` where at least
                // `COLS` columns are left.
                let sums = unsafe { tile::<FUSED>(rows, start, stride) };
                for (sums, out) in sums.iter().zip(out.chunks_exact_mut(n)) {
                    match out[from..].first_chunk_mut() {
                        Some(all) => *all = *sums,
                        None => out[from..].copy_from_slice(&sums[..width]),
                    }
                }
            }
        }
    }
    /// SAFETY: every row of `a` has a row of `COLS` values in `b`, `stride` after the last.
    #[inline(always)]
    #[allow(clippy::needless_range_loop)]
    unsafe fn tile<const FUSED: bool>(
        a: [&[f32]; ROWS],
        b: *const f32,
        stride: usize,
    ) -> [[f32; COLS]; ROWS] {
        let mut sums = [[0.; COLS]; ROWS];
        let a = a.map(|row| &row[..a[0].len()]);
        for i in 0..a[0].len() {
            // SAFETY: as promised.
            let row = unsafe { &*b.add(i * stride).cast::<[f32; COLS]>() };
            for r in 0..ROWS {
                let x = a[r][i];
                for c in 0..COLS {
                    sums[r][c] = add::<FUSED>(sums[r][c], row[c], x)
                }
            }
        }
        sums
    }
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
            ("random", []) => Ok(F64(random(&mut self.rng))),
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
            for workers in [2, 3, 4, 8, 10] {
                let c = a.mul(&b, workers).unwrap();
                assert_eq!(reference.data, c.data);
            }
            // The library of the system may add up in another order.
            let c = a.mul(&b, 0).unwrap();
            for (x, y) in reference.data.iter().zip(&c.data) {
                assert!((x - y).abs() < 1e-4, "{x} {y}")
            }
        }
    }
}
