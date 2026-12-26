use super::*;
use Value::{Array, F32, F64, Tensor as T};

const MAX: usize = 67_108_864;
const RANK: usize = 16;
#[derive(Clone, PartialEq)]
pub struct Tensor {
    pub(super) shape: Vec<usize>,
    pub(super) data: Rc<metal::Storage>,
}
pub(super) fn size(shape: &[usize]) -> R<usize> {
    if shape.len() > RANK {
        return Err("tensor rank exceeds 16".into());
    }
    shape.iter().try_fold(1usize, |n, &x| {
        n.checked_mul(x)
            .filter(|&v| v > 0 && v <= MAX)
            .ok_or_else(|| "tensor needs positive dimensions and at most 67108864 elements".into())
    })
}
fn dims(items: &Buffer) -> R<Vec<usize>> {
    if items.len() > RANK {
        return Err("tensor rank exceeds 16".into());
    }
    items
        .iter()
        .map(|x| usize::try_from(x.int()?).map_err(|_| "negative tensor dimension or index".into()))
        .collect()
}
pub(super) fn make(shape: Vec<usize>, data: Vec<f32>) -> Value {
    debug_assert_eq!(size(&shape), Ok(data.len()));
    T(Rc::new(Tensor {
        shape,
        data: Rc::new(data.into()),
    }))
}
fn parse(x: &Value, depth: usize, shape: &mut Vec<usize>, data: &mut Vec<f32>) -> R<()> {
    if let Array(a) = x {
        if depth >= RANK || a.len() == 0 {
            return Err("tensor expects nonempty arrays of rank <= 16".into());
        }
        if shape.len() == depth && data.is_empty() {
            shape.push(a.len());
            size(shape)?;
        }
        if shape.get(depth) != Some(&a.len()) {
            return Err("ragged tensor".into());
        }
        let last = shape.len() == depth + 1;
        match a.as_ref() {
            Buffer::Int(v) if last => data.extend(v.iter().map(|x| *x as f64 as f32)),
            Buffer::Real(v) if last => data.extend(v.iter().map(|x| *x as f32)),
            _ => {
                for v in a.iter() {
                    parse(&v, depth + 1, shape, data)?
                }
            }
        }
    } else {
        if depth != shape.len() {
            return Err("ragged tensor".into());
        }
        data.push(x.num()? as f32)
    }
    Ok(())
}
// Align dimensions from the right. Singleton axes reuse the same input.
fn broadcast(a: &[usize], b: &[usize]) -> R<Vec<usize>> {
    let mut out = vec![1; a.len().max(b.len())];
    for shape in [a, b] {
        for (dst, &d) in out.iter_mut().rev().zip(shape.iter().rev()) {
            if *dst != 1 && d != 1 && *dst != d {
                return Err(format!("cannot broadcast {a:?} and {b:?}"));
            }
            *dst = (*dst).max(d);
        }
    }
    size(&out)?;
    Ok(out)
}
/// Changes every value of a list with the one beside it. Several cores share long lists.
pub(super) fn each(dst: &mut [f32], src: &[f32], workers: usize, f: impl Fn(&mut f32, f32) + Sync) {
    debug_assert_eq!(dst.len(), src.len());
    let pass = |dst: &mut [f32], src: &[f32]| {
        for (d, s) in dst.iter_mut().zip(src) {
            f(d, *s)
        }
    };
    let size = parallel::piece(dst.len(), workers);
    if size >= dst.len() {
        return pass(dst, src);
    }
    let parts = dst.chunks_mut(size).zip(src.chunks(size)).collect();
    parallel::jobs(parts, |(d, s)| pass(d, s))
}
/// New rows of `width` values. Several cores share long lists.
///
/// SAFETY: `fill` gets the number of the first row and room for some, and writes every value.
pub(super) unsafe fn rows(
    count: usize,
    width: usize,
    workers: usize,
    fill: impl Fn(usize, &mut [std::mem::MaybeUninit<f32>]) + Sync,
) -> Vec<f32> {
    let len = count * width;
    let mut out = Vec::with_capacity(len);
    let room = &mut out.spare_capacity_mut()[..len];
    let size = parallel::piece(len, workers).next_multiple_of(width);
    if size >= len {
        fill(0, room)
    } else {
        let parts = room.chunks_mut(size).enumerate().collect();
        parallel::jobs(parts, |(i, part)| fill(i * (size / width), part))
    }
    // SAFETY: there is room for them, and all were written.
    unsafe { out.set_len(len) }
    out
}
/// What `f` makes of every value of `x` and the one beside it in `y`, which starts again
/// when it is shorter.
fn pairs(x: &[f32], y: &[f32], workers: usize, f: impl Fn(f32, f32) -> f32 + Sync) -> Vec<f32> {
    assert!(!y.is_empty() && x.len().is_multiple_of(y.len()));
    let width = if x.len() == y.len() { 1 } else { y.len() };
    // SAFETY: there are as many values of `x` as there is room, and at least as many of `y`
    // as in a part of them.
    unsafe {
        rows(x.len() / width, width, workers, |first, out| {
            let x = &x[first * width..][..out.len()];
            let y = &y[first * width % y.len()..];
            for (out, x) in out.chunks_mut(y.len()).zip(x.chunks(y.len())) {
                for ((out, x), y) in out.iter_mut().zip(x).zip(y) {
                    out.write(f(*x, *y));
                }
            }
        })
    }
}
/// The values of `b` times each value of `a`.
pub(super) fn outer(a: &[f32], b: &[f32], workers: usize) -> Vec<f32> {
    // SAFETY: every row has as many values as `b`.
    unsafe {
        rows(a.len(), b.len(), workers, |first, out| {
            for (out, x) in out.chunks_exact_mut(b.len()).zip(&a[first..]) {
                for (out, y) in out.iter_mut().zip(b) {
                    // Like every sum, this starts at 0, which has no sign.
                    out.write(x * y + 0.);
                }
            }
        })
    }
}
pub(super) fn index(mut i: usize, shape: &[usize], out: &[usize]) -> usize {
    if shape == out {
        return i;
    }
    let (mut p, mut stride) = (0, 1);
    for (&dim, &extent) in shape.iter().rev().zip(out.iter().rev()) {
        if dim != 1 {
            p += (i % extent) * stride
        }
        stride *= dim;
        i /= extent;
    }
    p
}
/// The product of two matrices, one of them turned around without a copy of it. The backward
/// pass needs these.
pub(super) fn gradient_product(
    a: &Tensor,
    b: &Tensor,
    transpose: metal::Transpose,
    workers: usize,
) -> R<Vec<f32>> {
    let shape = "invalid gradient product shape";
    let ([ar, ac], [br, bc]) = (a.shape.as_slice(), b.shape.as_slice()) else {
        return Err(shape.into());
    };
    let (m, k, q, n) = match transpose {
        metal::Transpose::None => (*ar, *ac, *br, *bc),
        metal::Transpose::Left => (*ac, *ar, *br, *bc),
        metal::Transpose::Right => (*ar, *ac, *bc, *br),
    };
    if k != q || m.checked_mul(k) != Some(a.data.len()) || k.checked_mul(n) != Some(b.data.len()) {
        return Err(shape.into());
    }
    size(&[m, n])?;
    if let Some(out) = metal::product(
        transpose,
        &a.data,
        &b.data,
        [m, k, n],
        [&[], &[], &[]],
        workers,
    )? {
        return Ok(out.into_vec());
    }
    // A layer with few outputs costs more to go around its input than to multiply. Add up
    // sample by sample, in the same order as the product would.
    if transpose == metal::Transpose::Left
        && n < 16
        && !by_system(a.data.len().saturating_mul(n), workers)
    {
        let mut out = vec![0.; m * n];
        for (row, d) in a.data.chunks_exact(m).zip(b.data.chunks_exact(n)) {
            if let [d] = d {
                each(&mut out, row, 1, |o, x| *o += x * d);
                continue;
            }
            for (o, &x) in out.chunks_exact_mut(n).zip(row) {
                for (o, &d) in o.iter_mut().zip(d) {
                    *o += x * d
                }
            }
        }
        return Ok(out);
    }
    Ok(math::product(&a.data, &b.data, k, n, transpose, workers))
}
/// Whether the library of the system does a product of so much work. It is faster than the
/// loops here from some size on.
pub(super) fn by_system(work: usize, workers: usize) -> bool {
    cfg!(target_os = "macos") && workers == 0 && work >= 16_384
}
pub(super) fn product(a: &Tensor, b: &Tensor, workers: usize) -> R<Value> {
    let (al, bl) = (a.shape.len(), b.shape.len());
    if al == 0 || bl == 0 {
        return Err("matmul requires vectors or higher rank".into());
    }
    let m = if al == 1 { 1 } else { a.shape[al - 2] };
    let k = a.shape[al - 1];
    let n = if bl == 1 { 1 } else { b.shape[bl - 1] };
    if k != b.shape[bl.saturating_sub(2)] {
        return Err(format!(
            "matmul shape mismatch {:?} @ {:?}",
            a.shape, b.shape
        ));
    }
    let (left, right) = (
        &a.shape[..al.saturating_sub(2)],
        &b.shape[..bl.saturating_sub(2)],
    );
    let batch = broadcast(left, right)?;
    let mut shape = batch.clone();
    if al > 1 {
        shape.push(m)
    }
    if bl > 1 {
        shape.push(n)
    }
    let len = size(&shape)?;
    if let Some(data) = metal::product(
        metal::Transpose::None,
        &a.data,
        &b.data,
        [m, k, n],
        [left, right, &batch],
        workers,
    )? {
        return Ok(T(Rc::new(Tensor {
            shape,
            data: Rc::new(data),
        })));
    }
    let (x, y) = (a.data.as_slice(), b.data.as_slice());
    if len == m * n {
        return Ok(make(
            shape,
            math::product(x, y, k, n, metal::Transpose::None, workers),
        ));
    }
    let mut out = vec![0.; len];
    let jobs = parallel::limit(workers);
    // The library of the system divides large products by itself.
    let system =
        cfg!(target_os = "macos") && workers == 0 && (m * n).saturating_mul(k) >= 2_000_000;
    let split =
        !system && size(&batch)? > 1 && jobs > 1 && out.len().saturating_mul(k) >= 2_000_000;
    parallel::chunks(
        &mut out,
        m * n,
        if split { jobs } else { 1 },
        |base, part| {
            for (j, dst) in part.chunks_exact_mut(m * n).enumerate() {
                let batch_id = base / (m * n) + j;
                let l = index(batch_id, left, &batch) * m * k;
                let r = index(batch_id, right, &batch) * k * n;
                dst.copy_from_slice(&math::product(
                    &x[l..l + m * k],
                    &y[r..r + k * n],
                    k,
                    n,
                    metal::Transpose::None,
                    if split { 1 } else { workers },
                ));
            }
        },
    );
    Ok(make(shape, out))
}
pub fn binary(a: &Value, op: &str, b: &Value, workers: usize) -> R<Value> {
    if matches!(op, "==" | "!=") {
        return Ok(Value::Bool((a == b) == (op == "==")));
    }
    fn view<'a>(v: &'a Value, tmp: &'a mut [f32; 1]) -> R<(&'a [usize], &'a [f32])> {
        if let T(t) = v {
            return Ok((&t.shape, &t.data));
        }
        tmp[0] = v.num()? as f32;
        Ok((&[], tmp))
    }
    let (mut l, mut r) = ([0.], [0.]);
    let (ls, x) = view(a, &mut l)?;
    let (rs, y) = view(b, &mut r)?;
    let shape = broadcast(ls, rs)?;
    let len = size(&shape)?;
    if op == "/" && y.contains(&0.) {
        return Err("division by zero".into());
    }
    macro_rules! apply{
        ($op:tt)=>{{
            if let [x]=*x { pairs(y,y,workers,|y,_|x $op y) }
            else if let [y]=*y { pairs(x,x,workers,|x,_|x $op y) }
            else if ls.ends_with(rs) { pairs(x,y,workers,|x,y|x $op y) }
            else if rs.ends_with(ls) { pairs(y,x,workers,|y,x|x $op y) }
            else {(0..len).map(|i|x[index(i,ls,&shape)] $op y[index(i,rs,&shape)]).collect()}
        }}
    }
    let out = match op {
        "+" => apply!(+),
        "-" => apply!(-),
        "*" => apply!(*),
        "/" => apply!(/),
        _ => return Err("invalid tensor operator".into()),
    };
    Ok(make(shape, out))
}
pub fn call(n: &str, v: &[Value], workers: usize) -> R<Value> {
    match (n, v) {
        ("tensor", [x @ Array(_)]) => {
            let (mut shape, mut data) = (vec![], vec![]);
            parse(x, 0, &mut shape, &mut data)?;
            Ok(make(shape, data))
        }
        ("tensor_fill", [Array(d), x]) => {
            let shape = dims(d)?;
            let data = vec![x.num()? as f32; size(&shape)?];
            Ok(make(shape, data))
        }
        ("shape", [T(a)]) => Ok(Array(Rc::new(Buffer::Int(
            a.shape.iter().map(|&x| x as i64).collect(),
        )))),
        ("flatten", [T(a)]) => Ok(Array(Rc::new(Buffer::Real(
            a.data.iter().map(|&x| x as f64).collect(),
        )))),
        ("sum", [T(a)]) => Ok(F64(a.data.iter().map(|&x| x as f64).sum())),
        ("relu", [T(a)]) => {
            let data = pairs(
                &a.data,
                &a.data,
                workers,
                |x, _| if x < 0. { 0. } else { x },
            );
            Ok(make(a.shape.clone(), data))
        }
        ("reshape", [T(a), Array(d)]) => {
            let shape = dims(d)?;
            if size(&shape)? != a.data.len() {
                return Err("reshape changes element count".into());
            }
            Ok(T(Rc::new(Tensor {
                shape,
                data: a.data.clone(),
            })))
        }
        ("tensor_at", [T(a), Array(d)]) => {
            let coords = dims(d)?;
            if coords.len() != a.shape.len() {
                return Err("tensor index rank mismatch".into());
            }
            let mut p = 0;
            for (&i, &dim) in coords.iter().zip(&a.shape) {
                if i >= dim {
                    return Err("tensor index out of bounds".into());
                }
                p = p * dim + i;
            }
            Ok(F32(a.data[p]))
        }
        ("transpose", [T(a)]) => {
            let mut shape = a.shape.clone();
            let l = shape.len();
            if l < 2 {
                return Err("transpose needs at least two axes".into());
            }
            let (m, n) = (shape[l - 2], shape[l - 1]);
            shape.swap(l - 2, l - 1);
            let mut data = vec![0.; a.data.len()];
            for (src, dst) in a.data.chunks_exact(m * n).zip(data.chunks_exact_mut(m * n)) {
                // Small squares keep both sides in the cache.
                for (top, left) in (0..m)
                    .step_by(32)
                    .flat_map(|i| (0..n).step_by(32).map(move |j| (i, j)))
                {
                    for i in top..(top + 32).min(m) {
                        for j in left..(left + 32).min(n) {
                            dst[j * m + i] = src[i * n + j]
                        }
                    }
                }
            }
            Ok(make(shape, data))
        }
        ("matmul", [T(a), T(b)]) => product(a, b, workers),
        _ => Err(format!("invalid arguments for {n}")),
    }
}
impl std::fmt::Display for Tensor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Tensor{:?} ", self.shape)?;
        if self.data.len() > 64 {
            return write!(f, "{:?} ... ({} values)", &self.data[..8], self.data.len());
        }
        fn show(
            f: &mut std::fmt::Formatter<'_>,
            shape: &[usize],
            data: &[f32],
        ) -> std::fmt::Result {
            if shape.is_empty() {
                return write!(f, "{}", data[0]);
            }
            write!(f, "[")?;
            for (i, part) in data.chunks_exact(data.len() / shape[0]).enumerate() {
                if i > 0 {
                    write!(f, ", ")?
                }
                show(f, &shape[1..], part)?
            }
            write!(f, "]")
        }
        show(f, &self.shape, &self.data)
    }
}

// Resolve legacy LP64 CBLAS only for large matrix work, leaving small scripts lightweight.
/// A product by the library of the system, or nothing when it cannot do that.
#[cfg(target_os = "macos")]
pub(super) fn accelerate(
    a: &[f32],
    b: &[f32],
    k: usize,
    n: usize,
    transpose: metal::Transpose,
) -> Option<Vec<f32>> {
    use std::{
        ffi::{c_char, c_void},
        sync::OnceLock,
    };
    unsafe extern "C" {
        fn dlopen(path: *const c_char, flags: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    type Gemm = unsafe extern "C" fn(
        i32,
        i32,
        i32,
        i32,
        i32,
        i32,
        f32,
        *const f32,
        i32,
        *const f32,
        i32,
        f32,
        *mut f32,
        i32,
    );
    static GEMM: OnceLock<Option<Gemm>> = OnceLock::new();
    // Loading all of Accelerate takes some milliseconds and MB, and only this part is needed.
    // It stays loaded for the lifetime of the cached function pointer.
    const PLACES: [&std::ffi::CStr; 2] = [
        c"/System/Library/Frameworks/Accelerate.framework/Versions/A/Frameworks/vecLib.framework/Versions/A/libBLAS.dylib",
        c"/System/Library/Frameworks/Accelerate.framework/Accelerate",
    ];
    // SAFETY: the path ends with a zero. The name found is that of a C function with exactly
    // these parameters, and the library is never closed.
    let find = |path: &std::ffi::CStr| unsafe {
        let h = dlopen(path.as_ptr(), 5);
        if h.is_null() {
            return None;
        }
        let p = dlsym(h, c"cblas_sgemm".as_ptr());
        (!p.is_null()).then(|| std::mem::transmute::<*mut c_void, Gemm>(p))
    };
    let gemm = (*GEMM.get_or_init(|| PLACES.into_iter().find_map(find)))?;
    if k == 0
        || n == 0
        || !a.len().is_multiple_of(k)
        || k.checked_mul(n) != Some(b.len())
        || [a.len(), b.len()].into_iter().any(|x| x == 0 || x > MAX)
    {
        return None;
    }
    let m = a.len() / k;
    let len = m.checked_mul(n).filter(|x| *x <= MAX)?;
    let mut c = Vec::with_capacity(len);
    let (m, k, n) = (m as i32, k as i32, n as i32);
    let ta = transpose == metal::Transpose::Left;
    let tb = transpose == metal::Transpose::Right;
    // SAFETY: checked row-major lengths above, all sizes fit i32, and c has room for the
    // result, which is only written because its factor is 0.
    unsafe {
        gemm(
            101,
            if ta { 112 } else { 111 },
            if tb { 112 } else { 111 },
            m,
            n,
            k,
            1.,
            a.as_ptr(),
            if ta { m } else { k },
            b.as_ptr(),
            if tb { k } else { n },
            0.,
            c.as_mut_ptr(),
            n,
        );
        c.set_len(len)
    }
    Some(c)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reshape_shares_storage() {
        let t = make(vec![2, 3], vec![1.; 6]);
        let d = Array(Rc::new(Buffer::Int(vec![3, 2])));
        let T(b) = call("reshape", &[t.clone(), d], 0).unwrap() else {
            panic!()
        };
        let T(a) = t else { panic!() };
        assert!(Rc::ptr_eq(&a.data, &b.data));
        assert_eq!(a.shape, [2, 3]);
        assert_eq!(b.shape, [3, 2]);
    }
    #[test]
    fn rectangular_large_tensor() {
        let (m, k, n) = (203, 207, 211);
        let sample = |r, c, modulus: usize| Tensor {
            shape: vec![r, c],
            data: Rc::new(
                (0..r * c)
                    .map(|i| (i % modulus) as f32 - 6.)
                    .collect::<Vec<_>>()
                    .into(),
            ),
        };
        let a = sample(m, k, 13);
        let b = sample(k, n, 11);
        let T(auto) = product(&a, &b, 0).unwrap() else {
            panic!()
        };
        let T(reference) = product(&a, &b, 1).unwrap() else {
            panic!()
        };
        assert_eq!(auto.data, reference.data);
        let transpose = |x: &Tensor| {
            let [r, c] = x.shape[..] else { unreachable!() };
            Tensor {
                shape: vec![c, r],
                data: Rc::new(
                    (0..r * c)
                        .map(|i| x.data[(i % r) * c + i / r])
                        .collect::<Vec<_>>()
                        .into(),
                ),
            }
        };
        for workers in [0, 1, 3] {
            let left = gradient_product(&transpose(&a), &b, metal::Transpose::Left, workers);
            let right = gradient_product(&a, &transpose(&b), metal::Transpose::Right, workers);
            assert_eq!(left.unwrap(), reference.data.as_slice());
            assert_eq!(right.unwrap(), reference.data.as_slice());
        }
    }
}
