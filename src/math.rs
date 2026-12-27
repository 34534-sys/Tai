use super::*;
use Value::{Array, Bool, F32, F64, Int};
use metal::Transpose;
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
/// A function for plain numbers and arrays. None: `builtin` has to decide.
pub type Plain = fn(&[Value]) -> Option<R<Value>>;
/// The function itself, for a place that calls it often.
pub(super) fn plain(n: &str) -> Option<Plain> {
    fn number(x: &Value) -> Option<f64> {
        match x {
            F64(x) => Some(*x),
            Int(x) => Some(*x as f64),
            _ => None,
        }
    }
    macro_rules! of_number {
        ($f:expr) => {
            |v| match v {
                [x] => number(x).map($f).map(|x| Ok(F64(x))),
                _ => None,
            }
        };
    }
    Some(match n {
        "f64" => of_number!(|x| x),
        "abs" => of_number!(f64::abs),
        "sqrt" => of_number!(f64::sqrt),
        "sin" => of_number!(f64::sin),
        "cos" => of_number!(f64::cos),
        "exp" => of_number!(f64::exp),
        "log" => of_number!(f64::ln),
        "pow" => |v| match v {
            [x, y] => Some(Ok(F64(power(number(x)?, number(y)?)))),
            _ => None,
        },
        "sum" => |v| match v {
            [Array(a)] => Some(a.sum().map(F64)),
            _ => None,
        },
        _ => return None,
    })
}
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
/// Compares exactly, also numbers that no decimal can hold.
pub(super) fn whole_and_real(a: i64, b: f64) -> std::cmp::Ordering {
    use std::cmp::Ordering::{Equal, Greater, Less};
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
/// `pow`. What most programs want is a square, which needs no more than a multiplication. The
/// compiler must not choose another way by itself, so that the last digit is always the same.
#[inline(always)]
pub fn power(x: f64, y: f64) -> f64 {
    if y == 2. {
        return x * x;
    }
    std::hint::black_box(x).powf(std::hint::black_box(y))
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
            data: product(
                &self.data,
                &b.data,
                self.cols,
                b.cols,
                Transpose::None,
                requested,
            ),
        })
    }
}
/// Rows of `k` values times `k` rows of `n` values. The left or the right side may lie in
/// memory column by column.
pub(super) fn product(
    a: &[f32],
    b: &[f32],
    k: usize,
    n: usize,
    turned: Transpose,
    requested: usize,
) -> Vec<f32> {
    // The safe entry point enforces every dimension used by the kernel.
    assert!(k > 0 && n > 0 && a.len().is_multiple_of(k));
    assert_eq!(k.checked_mul(n), Some(b.len()));
    if k == 1 {
        return tensor::outer(a, b, requested);
    }
    let work = a.len().saturating_mul(n);
    #[cfg(target_os = "macos")]
    if tensor::by_system(if n == 1 { work * 8 } else { work }, requested)
        && let Some(out) = tensor::accelerate(a, b, k, n, turned)
    {
        return out;
    }
    // Waking other cores takes about as long as a million products on one.
    let worth = match work {
        0..2_000_000 => 1,
        2_000_000..32_000_000 => 4,
        _ => usize::MAX,
    };
    let workers = parallel::limit(requested).min(worth);
    kernel::product(a, b, k, n, turned, workers)
}
/// Products on the cores of the processor. The compiler turns the loops with a fixed count
/// into vector instructions, so there is one source for all kinds of processors.
mod kernel {
    use super::{Transpose, parallel};
    use std::array::from_fn;
    /// The values that stay in registers on the way along the shared dimension.
    const ROWS: usize = 4;
    const COLS: usize = 16;
    struct Sides<'a> {
        a: &'a [f32],
        b: &'a [f32],
        m: usize,
        k: usize,
        n: usize,
        /// `a` lies in memory column by column.
        left: bool,
        /// The columns of `b` from this one on are in panels.
        from: usize,
        panels: &'a [f32],
    }
    /// Every value is added up in the same order, for any number of workers.
    pub fn product(
        a: &[f32],
        b: &[f32],
        k: usize,
        n: usize,
        turned: Transpose,
        workers: usize,
    ) -> Vec<f32> {
        use Transpose::{Left, None, Right};
        let m = a.len() / k;
        let mut out = vec![0.; m.checked_mul(n).expect("size of a product")];
        match turned {
            // A single row or column comes from the same sums with the sides swapped.
            Left if n == 1 => return product(b, a, k, m, None, workers),
            Right if m == 1 => return product(b, a, k, 1, None, workers),
            Left if k <= 2 || m <= 2 => return product(&turn(a, m), b, k, n, None, workers),
            Right if k <= 2 || m <= 2 => return product(a, &turn(b, k), k, n, None, workers),
            _ => {}
        }
        // Columns that are far apart in memory are put together once for all rows, and those
        // that do not fill the registers get others beside them.
        let from = if n == 1 || k <= 2 || m <= 2 {
            n
        } else if turned == Right || (n > 64 && m >= 16) {
            0
        } else {
            n / COLS * COLS
        };
        let panels = panels(b, k, n, from, turned == Right, workers);
        let sides = Sides {
            a,
            b,
            m,
            k,
            n,
            left: turned == Left,
            from,
            panels: &panels,
        };
        // Cores differ in speed, so each takes a few rows at a time.
        let size = match workers {
            ..=1 => m,
            _ => m.div_ceil(4 * workers).next_multiple_of(2 * ROWS),
        };
        let size = size.min(64);
        split(&mut out, size * n, workers, |i, part| {
            sides.multiply(i * size, part)
        });
        out
    }
    fn split(
        out: &mut [f32],
        size: usize,
        workers: usize,
        task: impl Fn(usize, &mut [f32]) + Sync,
    ) {
        let parts = out.chunks_mut(size).enumerate();
        if workers <= 1 {
            return parts.for_each(|(i, part)| task(i, part));
        }
        parallel::share(parts.collect(), workers, |(i, part)| task(i, part))
    }
    /// Turns columns of `width` rows into rows.
    fn turn(x: &[f32], width: usize) -> Vec<f32> {
        let column = |i| x[i..].iter().step_by(width).copied();
        (0..width).flat_map(column).collect()
    }
    /// The columns of `b` from one on, `COLS` of them beside each other in memory. What stands
    /// beside the last ones is not used.
    fn panels(
        b: &[f32],
        k: usize,
        n: usize,
        from: usize,
        turned: bool,
        workers: usize,
    ) -> Vec<f32> {
        let mut out = vec![0.; (n - from).div_ceil(COLS) * COLS * k];
        if out.is_empty() {
            return out;
        }
        let workers = if out.len() < 1 << 15 { 1 } else { workers };
        let count = (out.len() / COLS / k).div_ceil(if workers > 1 { 4 * workers } else { 1 });
        split(&mut out, count * COLS * k, workers, |i, part| {
            for (j, panel) in part
                .as_chunks_mut::<COLS>()
                .0
                .chunks_exact_mut(k)
                .enumerate()
            {
                let first = from + (i * count + j) * COLS;
                let width = (n - first).min(COLS);
                if turned {
                    for (c, column) in b[first * k..].chunks_exact(k).take(width).enumerate() {
                        for (to, x) in panel.iter_mut().zip(column) {
                            to[c] = *x
                        }
                    }
                } else {
                    for (to, row) in panel.iter_mut().zip(b.chunks_exact(n)) {
                        match row[first..].first_chunk() {
                            Some(all) => *to = *all,
                            None => to[..width].copy_from_slice(&row[first..]),
                        }
                    }
                }
            }
        });
        out
    }
    impl Sides<'_> {
        /// Some rows of the product, from `first` on.
        fn multiply(&self, first: usize, out: &mut [f32]) {
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2,fma")]
                fn wide(sides: &Sides, first: usize, out: &mut [f32]) {
                    sides.choose::<true>(first, out)
                }
                if crate::curves::fuses()
                    && is_x86_feature_detected!("avx2")
                    && is_x86_feature_detected!("fma")
                {
                    // SAFETY: the processor has both.
                    return unsafe { wide(self, first, out) };
                }
            }
            if cfg!(target_arch = "aarch64") && crate::curves::fuses() {
                self.choose::<true>(first, out)
            } else {
                self.choose::<false>(first, out)
            }
        }
        #[inline(always)]
        fn choose<const FUSED: bool>(&self, first: usize, out: &mut [f32]) {
            let &Sides { a, b, m, k, n, .. } = self;
            if n > 1 && k > 2 && m > 2 {
                return self.tiles::<FUSED>(first, out);
            }
            let a = &a[first * k..][..out.len() / n * k];
            if n == 1 {
                column::<FUSED>(a, b, out)
            } else {
                simple::<FUSED>(a, b, out, k, n)
            }
        }
        #[inline(always)]
        fn tiles<const FUSED: bool>(&self, first: usize, out: &mut [f32]) {
            let &Sides { a, b, m, k, n, .. } = self;
            let count = out.len() / n;
            assert!(a.len() == m * k && b.len() == k * n && first + count <= m);
            // Many tiles go along the same columns of `a`, so these are put together as well.
            let mut near = vec![];
            if self.left && n > 2 * COLS {
                near = vec![[0.; ROWS]; count.div_ceil(ROWS) * k];
                for (i, row) in a.chunks_exact(m).enumerate() {
                    let (whole, rest) = row[first..][..count].as_chunks();
                    for (r, x) in whole.iter().enumerate() {
                        near[r * k + i] = *x
                    }
                    if let Some(last) = near.get_mut(whole.len() * k + i) {
                        last[..rest.len()].copy_from_slice(rest)
                    }
                }
            }
            let near = near.as_flattened();
            let a = &a[if self.left { first } else { first * k }..];
            for start in (0..n).step_by(COLS) {
                let (panel, stride) = if start < self.from {
                    (&b[start..], n)
                } else {
                    (&self.panels[(start - self.from) * k..][..COLS * k], COLS)
                };
                for (r, out) in out.chunks_mut(ROWS * n).enumerate() {
                    // The last row fills up, and what comes of it is not used.
                    let last = out.len() / n - 1;
                    let rows = |x: &[f32], far: usize| from_fn(|i| x[i.min(last) * far..].as_ptr());
                    let r = r * ROWS;
                    // SAFETY: there are `k` rows of the panel, or of `b` with `COLS` columns
                    // left, and `k` values of all rows of `a`, by the lengths looked at above.
                    let sums = unsafe {
                        if !near.is_empty() {
                            let rows = from_fn(|i| near[r * k + i..].as_ptr());
                            tile::<FUSED>(rows, ROWS, panel.as_ptr(), stride, k)
                        } else if self.left {
                            tile::<FUSED>(rows(&a[r..], 1), m, panel.as_ptr(), stride, k)
                        } else {
                            tile::<FUSED>(rows(&a[r * k..], k), 1, panel.as_ptr(), stride, k)
                        }
                    };
                    for (sums, out) in sums.iter().zip(out.chunks_exact_mut(n)) {
                        match out[start..].first_chunk_mut() {
                            Some(all) => *all = *sums,
                            None => out[start..].copy_from_slice(&sums[..n - start]),
                        }
                    }
                }
            }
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
            let rows: [_; ROWS] = from_fn(|r| &rows[r.min(last) * k..][..k]);
            let mut sums = [0.; ROWS];
            for (i, &x) in b.iter().enumerate() {
                for r in 0..ROWS {
                    sums[r] = add::<FUSED>(sums[r], rows[r][i], x)
                }
            }
            out.copy_from_slice(&sums[..=last])
        }
    }
    /// SAFETY: every row of `a` has `k` values, each `step` after the last, and `b` has `k` rows
    /// of `COLS` values, each `stride` after the last.
    #[inline(always)]
    #[allow(clippy::needless_range_loop)]
    unsafe fn tile<const FUSED: bool>(
        a: [*const f32; ROWS],
        step: usize,
        b: *const f32,
        stride: usize,
        k: usize,
    ) -> [[f32; COLS]; ROWS] {
        let mut sums = [[0.; COLS]; ROWS];
        for i in 0..k {
            // SAFETY: as promised.
            let row = unsafe { &*b.add(i * stride).cast::<[f32; COLS]>() };
            for r in 0..ROWS {
                // SAFETY: as promised.
                let x = unsafe { *a[r].add(i * step) };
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
            ("pow", [a, b]) => Ok(F64(power(a.num()?, b.num()?))),
            ("seed", [Int(x)]) => {
                self.rng = *x as u64;
                Ok(Value::Unit)
            }
            ("random", []) => Ok(F64(small::random(&mut self.rng))),
            ("clock_ms", []) => Ok(F64(small::clock(&mut self.start))),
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
                    match row.as_ref() {
                        Buffer::Int(v) => {
                            let v = v.iter().map(|x| *x as f64 as f32);
                            dst.iter_mut().zip(v).for_each(|(y, x)| *y = x)
                        }
                        Buffer::Real(v) => {
                            let v = v.iter().map(|x| *x as f32);
                            dst.iter_mut().zip(v).for_each(|(y, x)| *y = x)
                        }
                        _ => {
                            for (x, y) in row.iter().zip(dst) {
                                *y = x.num()? as f32
                            }
                        }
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
                        .sum::<R<f64>>()?
                        + 0.))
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
    fn rows_from_any_storage() {
        let array = |b| Value::Array(Rc::new(b));
        // The last one is rounded twice, to a decimal first.
        let ints = [0, -7, i64::MAX, i64::MIN, (1 << 60) + (1 << 36) + 1];
        let reals = [-0., 0.1, 1e300, 1e-300, 16_777_217.];
        let stored = [
            array(Buffer::Int(ints.to_vec())),
            array(Buffer::Real(reals.to_vec())),
        ];
        let mixed = [
            array(Buffer::Mixed(ints.map(Value::Int).to_vec())),
            array(Buffer::Mixed(reals.map(Value::F64).to_vec())),
        ];
        for name in ["matrix", "tensor"] {
            let bits = |rows: &[Value; 2]| -> Vec<u32> {
                let rows = array(Buffer::Mixed(rows.to_vec()));
                match Vm::default().builtin(name, &[rows]).unwrap() {
                    Value::Matrix(m) => m.data.iter().map(|x| x.to_bits()).collect(),
                    Value::Tensor(t) => t.data.iter().map(|x| x.to_bits()).collect(),
                    _ => unreachable!(),
                }
            };
            assert_eq!(bits(&stored), bits(&mixed), "{name}");
        }
    }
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
            (1, 70, 90),
            (90, 70, 1),
            (2, 9, 40),
            (40, 2, 33),
            (3, 3, 17),
            (7, 5, 15),
            (70, 20, 100),
            (301, 40, 130),
        ] {
            let mut a = Matrix::new(m, k, 0.).unwrap();
            let mut b = Matrix::new(k, n, 0.).unwrap();
            for (i, v) in a.data.iter_mut().enumerate() {
                *v = ((i * 17 % 53) as f32 - 23.) / 13.
            }
            for (i, v) in b.data.iter_mut().enumerate() {
                *v = ((i * 23 % 47) as f32 - 22.) / 17.
            }
            let reference = a.mul(&b, 1).unwrap().data;
            let turn = |x: &Matrix| {
                let at = |i| x.data[i % x.rows * x.cols + i / x.rows];
                (0..x.data.len()).map(at).collect::<Vec<f32>>()
            };
            let (left, right) = (turn(&a), turn(&b));
            let (k, n) = (k as usize, n as usize);
            let sides = [
                (&a.data, &b.data, Transpose::None),
                (&left, &b.data, Transpose::Left),
                (&a.data, &right, Transpose::Right),
            ];
            for (a, b, turned) in sides {
                for workers in [1, 2, 3, 4, 8, 10] {
                    if k > 1 {
                        assert!(kernel::product(a, b, k, n, turned, workers) == reference)
                    }
                    assert!(product(a, b, k, n, turned, workers) == reference)
                }
                // The library of the system may add up in another order.
                let c = product(a, b, k, n, turned, 0);
                assert_eq!(c.len(), reference.len());
                for (x, y) in reference.iter().zip(&c) {
                    assert!((x - y).abs() < 1e-4, "{x} {y}")
                }
            }
        }
    }
}
