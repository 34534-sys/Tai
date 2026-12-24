// Synchronous partitioning: the caller owns all data and does not return
// until every job finishes. Each callback takes one exclusive output slice.
use std::sync::{Mutex, OnceLock};
pub fn available() -> usize {
    static COUNT: OnceLock<usize> = OnceLock::new();
    *COUNT.get_or_init(|| std::thread::available_parallelism().map_or(1, usize::from))
}
pub fn limit(requested: usize) -> usize {
    if requested == 0 {
        available().min(8)
    } else {
        requested.min(available())
    }
}
#[cfg(target_os = "macos")]
fn apply<F: Fn(usize) + Sync>(jobs: usize, task: F) {
    use std::ffi::c_void;
    unsafe extern "C" {
        fn dispatch_get_global_queue(priority: isize, flags: usize) -> *mut c_void;
        fn dispatch_apply_f(
            iterations: usize,
            queue: *mut c_void,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void, usize),
        );
    }
    extern "C" fn run<F: Fn(usize) + Sync>(ptr: *mut c_void, i: usize) {
        // SAFETY: dispatch_apply_f is synchronous, the pointer is borrowed from
        // task below and never mutated. F: Sync permits concurrent shared calls.
        let f = unsafe { &*ptr.cast::<F>() };
        f(i)
    }
    // SAFETY: the system default concurrent queue owns its worker threads.
    // Neither the closure nor any borrowed output escapes this call.
    unsafe {
        dispatch_apply_f(
            jobs,
            dispatch_get_global_queue(0, 0),
            std::ptr::from_ref(&task).cast_mut().cast(),
            run::<F>,
        )
    }
}
#[cfg(not(target_os = "macos"))]
fn apply<F: Fn(usize) + Sync>(jobs: usize, task: F) {
    std::thread::scope(|s| {
        for i in 1..jobs {
            let f = &task;
            s.spawn(move || f(i));
        }
        task(0)
    })
}
pub fn chunks<T: Send, F: Fn(usize, &mut [T]) + Sync>(
    out: &mut [T],
    unit: usize,
    workers: usize,
    task: F,
) {
    if out.is_empty() {
        return;
    }
    if workers <= 1 || out.len() <= unit {
        return task(0, out);
    }
    let size = out.len().div_ceil(unit).div_ceil(workers) * unit;
    let parts = out.chunks_mut(size).enumerate().collect();
    jobs(parts, |(i, part)| task(i * size, part))
}
/// Runs a task for every job. None of them may need another one.
pub fn jobs<T: Send>(all: Vec<T>, task: impl Fn(T) + Sync) {
    let all: Vec<_> = all.into_iter().map(|x| Mutex::new(Some(x))).collect();
    apply(all.len(), |i| {
        if let Some(x) = all[i].lock().unwrap().take() {
            task(x)
        }
    })
}
/// How many values of many one core should take at a time, for work that only takes a few
/// instructions each. All of them, when several cores would not save time.
pub fn piece(len: usize, requested: usize) -> usize {
    const PIECE: usize = 32_768;
    // Elsewhere every call starts new threads.
    let least = PIECE * if cfg!(target_os = "macos") { 4 } else { 64 };
    let workers = if len < least { 1 } else { limit(requested) };
    match workers {
        ..=1 => len.max(1),
        // The system hands out pieces when a core gets free, and cores differ in speed.
        _ if cfg!(target_os = "macos") && requested == 0 => PIECE,
        _ => len.div_ceil(workers),
    }
}

// Only plain integers cross workers. Tai objects remain on the calling thread.
pub fn map<F, G>(start: i64, end: i64, requested: usize, make: F) -> super::R<super::Value>
where
    F: Fn() -> G + Sync,
    G: FnMut(i64) -> super::R<i64>,
{
    let count = end.saturating_sub(start).max(0);
    if count > 8_388_608 {
        return Err("parallel_map range exceeds 8388608 elements".into());
    }
    let mut out = vec![0i64; count as usize];
    let failure = Mutex::new(None::<(i64, String)>);
    let workers = if requested == 0 && count < 4096 {
        1
    } else {
        limit(requested)
    };
    chunks(&mut out, 1, workers, |base, part| {
        let mut f = make();
        for (j, elem) in part.iter_mut().enumerate() {
            let x = start + (base + j) as i64;
            match f(x) {
                Ok(y) => *elem = y,
                Err(e) => {
                    let mut err = failure.lock().unwrap();
                    if err.as_ref().is_none_or(|(i, _)| x < *i) {
                        *err = Some((x, e))
                    }
                    break;
                }
            }
        }
    });
    if let Some((x, e)) = failure.into_inner().unwrap() {
        return Err(format!("parallel_map at {x}: {e}"));
    }
    Ok(super::Value::Array(std::rc::Rc::new(super::Buffer::Int(
        out,
    ))))
}

// Background file reads share their handle across aliases. The last owner
// joins an unconsumed read, so no worker outlives the task.
use std::sync::atomic::{AtomicUsize, Ordering};
static OUTSTANDING: AtomicUsize = AtomicUsize::new(0);
pub struct ReadTask(std::cell::RefCell<Option<std::thread::JoinHandle<super::R<String>>>>);
impl PartialEq for ReadTask {
    fn eq(&self, b: &Self) -> bool {
        std::ptr::eq(self, b)
    }
}
impl ReadTask {
    pub fn start(path: &str) -> super::R<Self> {
        let path = path.to_owned();
        if OUTSTANDING.fetch_add(1, Ordering::Relaxed) >= 8 {
            OUTSTANDING.fetch_sub(1, Ordering::Relaxed);
            return Err("await a read before starting more than 8 tasks".into());
        }
        let result = std::thread::Builder::new()
            .name("tai-read".into())
            .spawn(move || {
                if !std::fs::metadata(&path)
                    .map_err(|e| format!("{path}: {e}"))?
                    .is_file()
                {
                    return Err(format!("{path}: expected regular file"));
                }
                std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))
            });
        match result {
            Ok(job) => Ok(Self(std::cell::RefCell::new(Some(job)))),
            Err(e) => {
                OUTSTANDING.fetch_sub(1, Ordering::Relaxed);
                Err(e.to_string())
            }
        }
    }
    pub fn wait(&self) -> super::R<String> {
        let job = self.0.borrow_mut().take().ok_or("read already awaited")?;
        let r = job.join();
        OUTSTANDING.fetch_sub(1, Ordering::Relaxed);
        r.map_err(|_| "read thread failed")?
    }
}
impl Drop for ReadTask {
    fn drop(&mut self) {
        if self.0.get_mut().is_some() {
            let _ = self.wait();
        }
    }
}
