use super::*;
use std::cell::Cell;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Auto,
    Cpu,
    Metal,
}
thread_local! {
    static MODE:Cell<Mode>=const{Cell::new(Mode::Auto)};
    static LAST:Cell<&'static str>=const{Cell::new("none")};
}
pub const FUNCTIONS: &[&str] = &[
    "metal_available",
    "set_device",
    "device",
    "last_backend",
    "to_metal",
    "to_cpu",
];
#[cfg(target_os = "macos")]
mod native {
    use std::ffi::c_void;
    unsafe extern "C" {
        fn tai_wrap(
            bytes: *const f32,
            len: usize,
            owner: *const c_void,
            release: unsafe extern "C" fn(*const c_void),
        ) -> *mut c_void;
        fn tai_available() -> i32;
        fn tai_buffer(bytes: usize, data: *mut *mut f32) -> *mut c_void;
        fn tai_release(ptr: *mut c_void);
        fn tai_product(
            a: *mut c_void,
            b: *mut c_void,
            c: *mut c_void,
            m: usize,
            k: usize,
            n: usize,
            start: usize,
            count: usize,
            pairs: *const usize,
            transpose: i32,
        ) -> i32;
    }
    pub fn available() -> bool {
        // SAFETY: pthread_once initializes and retains the process-wide device.
        unsafe { tai_available() != 0 }
    }
    pub struct Buffer {
        owner: *mut c_void,
        ptr: *mut f32,
        len: usize,
    }
    impl Drop for Buffer {
        fn drop(&mut self) {
            // SAFETY: each successful tai_buffer returns one retained object.
            unsafe { tai_release(self.owner) }
        }
    }
    impl Buffer {
        pub fn new(len: usize) -> Option<Self> {
            let mut ptr = std::ptr::null_mut();
            // SAFETY: valid out-pointer, byte count bounded by Tai's tensor limit.
            let owner = unsafe { tai_buffer(len.checked_mul(4)?, &mut ptr) };
            if owner.is_null() {
                return None;
            }
            Some(Self { owner, ptr, len })
        }
        pub fn upload(data: &super::Storage) -> Option<Self> {
            use super::Arc;
            if let super::Storage::Aligned(v) = data {
                unsafe extern "C" fn release(owner: *const c_void) {
                    // SAFETY: single extra reference from into_raw below.
                    unsafe { drop(Arc::<Vec<f32>>::from_raw(owner.cast())) }
                }
                let context = Arc::into_raw(v.clone()).cast();
                // SAFETY: Metal only reads this allocation. The callback owns
                // its extra reference until buffer destruction. Mutations use
                // Arc::make_mut, so the allocation remains stable.
                let owner = unsafe { tai_wrap(v.as_ptr(), v.len() * 4, context, release) };
                if !owner.is_null() {
                    return Some(Self {
                        owner,
                        ptr: v.as_ptr().cast_mut(),
                        len: v.len(),
                    });
                }
                // SAFETY: an unsuccessful wrap never adopts the reference.
                unsafe { release(context) }
            }
            let buf = Self::new(data.len())?;
            // SAFETY: freshly allocated shared storage is exclusive and disjoint.
            unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), buf.ptr, buf.len) }
            Some(buf)
        }
        pub fn slice(&self) -> &[f32] {
            // SAFETY: MTLBuffer owns aligned, initialized shared storage. Its
            // lifetime covers this borrow. Encoding always waits for completion.
            unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
        }
        pub fn encode(
            &mut self,
            a: &Self,
            b: &Self,
            spec: ([usize; 3], super::Transpose),
            start: usize,
            count: usize,
            pairs: &[[usize; 2]],
        ) -> bool {
            let ([m, k, n], transpose) = spec;
            let map = if pairs.is_empty() {
                std::ptr::null()
            } else {
                assert_eq!(pairs.len(), count);
                pairs.as_ptr().cast()
            };
            // SAFETY: only a fresh output is mutated. The bridge bounds-checks
            // matrix ranges and finishes the command before releasing borrows.
            unsafe {
                tai_product(
                    a.owner,
                    b.owner,
                    self.owner,
                    m,
                    k,
                    n,
                    start,
                    count,
                    map,
                    transpose as i32,
                ) != 0
            }
        }
    }
}
#[cfg(target_os = "macos")]
use native::available;
#[cfg(not(target_os = "macos"))]
fn available() -> bool {
    false
}

pub enum Storage {
    Host(Vec<f32>),
    Aligned(Arc<Vec<f32>>),
    #[cfg(target_os = "macos")]
    Shared(native::Buffer),
}
impl From<Vec<f32>> for Storage {
    fn from(v: Vec<f32>) -> Self {
        // Avoid an extra allocation for small values. The bridge checks
        // the actual system page alignment before using the no-copy API.
        if cfg!(target_os = "macos")
            && v.len() >= 65536
            && v.len().is_multiple_of(1024)
            && (v.as_ptr() as usize).is_multiple_of(4096)
        {
            Self::Aligned(Arc::new(v))
        } else {
            Self::Host(v)
        }
    }
}
impl Clone for Storage {
    fn clone(&self) -> Self {
        Self::Host(self.to_vec())
    }
}
impl PartialEq for Storage {
    fn eq(&self, rhs: &Self) -> bool {
        self.as_slice() == rhs.as_slice()
    }
}
impl std::fmt::Debug for Storage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_slice().fmt(f)
    }
}
impl Deref for Storage {
    type Target = [f32];
    fn deref(&self) -> &[f32] {
        match self {
            Self::Host(data) => data,
            Self::Aligned(data) => data,
            #[cfg(target_os = "macos")]
            Self::Shared(buf) => buf.slice(),
        }
    }
}
impl DerefMut for Storage {
    fn deref_mut(&mut self) -> &mut [f32] {
        #[cfg(target_os = "macos")]
        if matches!(self, Self::Shared(_)) {
            *self = Self::Host(self.to_vec())
        }
        match self {
            Self::Host(v) => v,
            Self::Aligned(v) => Arc::make_mut(v).as_mut_slice(),
            #[cfg(target_os = "macos")]
            _ => unreachable!(),
        }
    }
}
impl Storage {
    pub fn as_slice(&self) -> &[f32] {
        self
    }
    pub fn into_vec(self) -> Vec<f32> {
        match self {
            Self::Host(v) => v,
            Self::Aligned(v) => Arc::unwrap_or_clone(v),
            #[cfg(target_os = "macos")]
            Self::Shared(buf) => buf.slice().to_vec(),
        }
    }
    fn shared(&self) -> bool {
        match self {
            Self::Host(_) | Self::Aligned(_) => false,
            #[cfg(target_os = "macos")]
            Self::Shared(_) => true,
        }
    }
    fn upload(&self) -> R<Self> {
        #[cfg(target_os = "macos")]
        if let Some(b) = native::Buffer::upload(self) {
            return Ok(Self::Shared(b));
        }
        Err(if cfg!(target_os = "macos") {
            "Metal unavailable or shared allocation failed"
        } else {
            metal_missing(false)
        }
        .into())
    }
}
fn metal_missing(macos: bool) -> &'static str {
    if macos {
        "Metal unavailable"
    } else {
        "Metal requires macOS"
    }
}
fn parse_mode(name: &str) -> R<Mode> {
    match name {
        "auto" => Ok(Mode::Auto),
        "cpu" => Ok(Mode::Cpu),
        "metal" if available() => Ok(Mode::Metal),
        "metal" => Err(metal_missing(cfg!(target_os = "macos")).into()),
        _ => Err("expected auto, cpu or metal".into()),
    }
}
// Scope only the requested mode. last_backend still reports the actual work.
pub(super) struct DeviceScope(Mode);
impl Drop for DeviceScope {
    fn drop(&mut self) {
        MODE.set(self.0);
    }
}
pub(super) fn scoped_device(name: &str) -> R<DeviceScope> {
    Ok(DeviceScope(MODE.replace(parse_mode(name)?)))
}
pub fn call(n: &str, args: &[Value]) -> R<Value> {
    use Value::{String as Text, Tensor as T};
    match (n, args) {
        ("metal_available", []) => Ok(Value::Bool(available())),
        ("device", []) => Ok(Text(Rc::new(
            match MODE.get() {
                Mode::Auto => "auto",
                Mode::Cpu => "cpu",
                Mode::Metal => "metal",
            }
            .into(),
        ))),
        ("last_backend", []) => Ok(Text(Rc::new(LAST.get().into()))),
        ("set_device", [Text(name)]) => {
            MODE.set(parse_mode(name)?);
            Ok(Value::Unit)
        }
        ("to_metal" | "to_cpu", [T(t)]) => {
            let gpu = n == "to_metal";
            if gpu == t.data.shared() {
                return Ok(T(t.clone()));
            }
            let data = if gpu {
                t.data.upload()?
            } else {
                Storage::Host(t.data.to_vec())
            };
            Ok(T(Rc::new(tensor::Tensor {
                shape: t.shape.clone(),
                data: Rc::new(data),
            })))
        }
        ("to_metal" | "to_cpu", [Value::Tracked(_)]) => {
            Err("use detach before transferring a tracked tensor".into())
        }
        _ => Err(format!("invalid arguments for {n}")),
    }
}
#[derive(Clone, Copy, PartialEq)]
#[repr(i32)]
pub enum Transpose {
    None = 0,
    #[cfg(target_os = "macos")]
    Left = 1,
    #[cfg(target_os = "macos")]
    Right = 2,
}
pub fn product(
    transpose: Transpose,
    a: &Storage,
    b: &Storage,
    dims: [usize; 3],
    axes: [&[usize]; 3],
    workers: usize,
) -> R<Option<Storage>> {
    LAST.set("none");
    let mode = MODE.get();
    #[cfg(not(target_os = "macos"))]
    let _ = (transpose, a, b, dims, axes, workers);
    #[cfg(target_os = "macos")]
    {
        let [m, _, n] = dims;
        let [left, right, batch] = axes;
        let batches = batch.iter().product::<usize>();
        let auto = choose_gpu(dims, workers, a.shared(), b.shared());
        if mode == Mode::Metal || (mode == Mode::Auto && auto) {
            let compute = || -> Option<Storage> {
                if !available() {
                    return None;
                }
                let (ta, tb);
                let x = match a {
                    Storage::Shared(buf) => buf,
                    v => {
                        ta = native::Buffer::upload(v)?;
                        &ta
                    }
                };
                let y = if std::ptr::eq(a, b) {
                    x
                } else {
                    match b {
                        Storage::Shared(buf) => buf,
                        v => {
                            tb = native::Buffer::upload(v)?;
                            &tb
                        }
                    }
                };
                let mut out = native::Buffer::new(m * n * batches)?;
                let broadcast = left != batch || right != batch;
                let chunk = if broadcast { 128 } else { 1024 };
                let mut pairs = Vec::new();
                for start in (0..batches).step_by(chunk) {
                    let count = (batches - start).min(chunk);
                    pairs.clear();
                    if broadcast {
                        pairs.extend((start..start + count).map(|i| {
                            [
                                tensor::index(i, left, batch),
                                tensor::index(i, right, batch),
                            ]
                        }));
                    }
                    if !out.encode(x, y, (dims, transpose), start, count, &pairs) {
                        return None;
                    }
                }
                Some(Storage::Shared(out))
            };
            if let Some(data) = compute() {
                LAST.set("metal");
                return Ok(Some(data));
            }
        }
    }
    if mode == Mode::Metal {
        return Err("Metal product failed".into());
    }
    LAST.set("cpu");
    Ok(None)
}

// Conservative M5 crossover points. Avoid paying GPU setup and two
// full uploads on medium-sized products with conventional CPU inputs.
#[cfg(target_os = "macos")]
fn choose_gpu([m, k, n]: [usize; 3], workers: usize, a: bool, b: bool) -> bool {
    let edge: usize = match (a, b) {
        (true, true) => 1536,
        (false, false) => 4096,
        _ => 2048,
    };
    workers == 0 && m.min(k).min(n) >= 1024 && m.saturating_mul(k).saturating_mul(n) >= edge.pow(3)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    fn shared_storage_survives_host_changes() {
        if !available() {
            return;
        }
        let mut src = Storage::from(vec![2f32; 1024 * 1024]);
        let mut shared = src.upload().unwrap();
        eprintln!(
            "wrapped input: {}",
            std::ptr::eq(src.as_ptr(), shared.as_ptr())
        );
        src[0] = 42.;
        drop(src);
        assert_eq!(shared[0], 2.);
        shared[1] = 3.;
        assert_eq!(shared[1], 3.);
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn routing_accounts_for_transfers_and_workers() {
        assert!(!choose_gpu([1024; 3], 0, true, true));
        assert!(choose_gpu([1536; 3], 0, true, true));
        assert!(!choose_gpu([2048; 3], 0, false, false));
        assert!(choose_gpu([2048; 3], 0, true, false));
        assert!(choose_gpu([4096; 3], 0, false, false));
        assert!(!choose_gpu([4096; 3], 1, true, true));
        assert!(!choose_gpu([8192, 2, 8192], 0, true, true));
    }
    #[test]
    fn missing_metal_message() {
        assert_eq!(metal_missing(false), "Metal requires macOS");
        assert_eq!(metal_missing(true), "Metal unavailable");
    }
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn metal_device_needs_macos() {
        assert!(matches!(scoped_device("metal"), Err(e) if e == "Metal requires macOS"));
        assert!(scoped_device("cpu").is_ok());
        assert!(
            matches!(Storage::from(vec![1f32]).upload(), Err(e) if e == "Metal requires macOS")
        );
    }
}
