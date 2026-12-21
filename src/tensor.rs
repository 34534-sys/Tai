use super::*;
use Value::{Array, F32, F64, Tensor as T};

const MAX: usize = 67_108_864;
const RANK: usize = 16;
#[derive(Clone, PartialEq)]
pub struct Tensor {
    pub(super) shape: Vec<usize>,
    pub(super) data: Rc<metal::Storage>,
}
fn size(shape: &[usize]) -> R<usize> {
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
        for v in a.iter() {
            parse(&v, depth + 1, shape, data)?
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
// Dense backward products can read original matrices with a transposed stride.
// Leave vector promotion, batch broadcasting and portable CPU loops to product().
#[cfg(target_os = "macos")]
pub(super) fn gradient_product(
    a: &Tensor,
    b: &Tensor,
    transpose: metal::Transpose,
    workers: usize,
) -> R<Option<Vec<f32>>> {
    let ([ar, ac], [br, bc]) = (a.shape.as_slice(), b.shape.as_slice()) else {
        return Ok(None);
    };
    let (m, k, q, n) = match transpose {
        metal::Transpose::Left => (*ac, *ar, *br, *bc),
        metal::Transpose::Right => (*ar, *ac, *bc, *br),
        metal::Transpose::None => return Ok(None),
    };
    if k != q || m.checked_mul(k) != Some(a.data.len()) || k.checked_mul(n) != Some(b.data.len()) {
        return Err("invalid gradient product shape".into());
    }
    let len = size(&[m, n])?;
    if let Some(out) = metal::product(
        transpose,
        &a.data,
        &b.data,
        [m, k, n],
        [&[], &[], &[]],
        workers,
    )? {
        return Ok(Some(out.into_vec()));
    }
    if workers == 0 && len.saturating_mul(k) >= 2_000_000 {
        let mut out = vec![0.; len];
        if accelerate(&a.data, &b.data, &mut out, k, n, transpose) {
            return Ok(Some(out));
        }
    }
    Ok(None)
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
    let mut out = vec![0.; len];
    let (x, y) = (a.data.as_slice(), b.data.as_slice());
    let jobs = parallel::limit(workers);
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
                #[cfg(target_os = "macos")]
                if system
                    && accelerate(
                        &x[l..l + m * k],
                        &y[r..r + k * n],
                        dst,
                        k,
                        n,
                        metal::Transpose::None,
                    )
                {
                    continue;
                }
                math::product(
                    &x[l..l + m * k],
                    &y[r..r + k * n],
                    dst,
                    k,
                    n,
                    if split { 1 } else { workers },
                );
            }
        },
    );
    Ok(make(shape, out))
}
pub fn binary(a: &Value, op: &str, b: &Value) -> R<Value> {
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
            if ls==rs {x.iter().zip(y).map(|(&a,&b)|a $op b).collect()}
            else if x.len()==1 {y.iter().map(|&b|x[0] $op b).collect()}
            else if y.len()==1 {x.iter().map(|&a|a $op y[0]).collect()}
            else if ls.ends_with(rs) {
                let mut values=Vec::with_capacity(len);
                for row in x.chunks_exact(y.len()){
                    values.extend(row.iter().zip(y).map(|(&a,&b)|a $op b));
                }
                values
            }
            else if rs.ends_with(ls) {
                let mut values=Vec::with_capacity(len);
                for row in y.chunks_exact(x.len()){
                    values.extend(x.iter().zip(row).map(|(&a,&b)|a $op b));
                }
                values
            }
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
        ("relu", [T(a)]) => Ok(make(
            a.shape.clone(),
            a.data
                .iter()
                .map(|&x| if x < 0. { 0. } else { x })
                .collect(),
        )),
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
                for i in 0..m {
                    for j in 0..n {
                        dst[j * m + i] = src[i * n + j]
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
#[cfg(target_os = "macos")]
fn accelerate(
    a: &[f32],
    b: &[f32],
    c: &mut [f32],
    k: usize,
    n: usize,
    transpose: metal::Transpose,
) -> bool {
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
    // Keep the framework loaded for the lifetime of the cached function pointer.
    let Some(gemm) = GEMM.get_or_init(|| unsafe {
        let h = dlopen(
            c"/System/Library/Frameworks/Accelerate.framework/Accelerate".as_ptr(),
            5,
        );
        if h.is_null() {
            return None;
        }
        let p = dlsym(h, c"cblas_sgemm".as_ptr());
        if p.is_null() {
            None
        } else {
            Some(std::mem::transmute::<*mut c_void, Gemm>(p))
        }
    }) else {
        return false;
    };
    if k == 0
        || n == 0
        || !a.len().is_multiple_of(k)
        || k.checked_mul(n) != Some(b.len())
        || (a.len() / k).checked_mul(n) != Some(c.len())
        || [a.len(), b.len(), c.len()]
            .into_iter()
            .any(|x| x == 0 || x > MAX)
    {
        return false;
    }
    let (m, k, n) = ((a.len() / k) as i32, k as i32, n as i32);
    let ta = transpose == metal::Transpose::Left;
    let tb = transpose == metal::Transpose::Right;
    // SAFETY: checked row-major lengths above, all sizes fit i32 and c is exclusive.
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
        )
    }
    true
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
        #[cfg(target_os = "macos")]
        {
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
            let left = gradient_product(&transpose(&a), &b, metal::Transpose::Left, 0)
                .unwrap()
                .unwrap();
            let right = gradient_product(&a, &transpose(&b), metal::Transpose::Right, 0)
                .unwrap()
                .unwrap();
            assert_eq!(left, reference.data.as_slice());
            assert_eq!(right, reference.data.as_slice());
        }
    }
}
