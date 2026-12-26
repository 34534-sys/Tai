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
// None of this depends on what the task is, so a program has it once and not for each task.
type Task<'a> = &'a (dyn Fn(usize) + Sync);
#[cfg(target_os = "macos")]
fn apply(jobs: usize, task: Task) {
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
    extern "C" fn run(ptr: *mut c_void, i: usize) {
        // SAFETY: dispatch_apply_f is synchronous, the pointer is borrowed from
        // task below and never mutated. Sync permits concurrent shared calls.
        let f = unsafe { *ptr.cast::<Task>() };
        f(i)
    }
    // SAFETY: the system default concurrent queue owns its worker threads.
    // Neither the closure nor any borrowed output escapes this call.
    unsafe {
        dispatch_apply_f(
            jobs,
            dispatch_get_global_queue(0, 0),
            std::ptr::from_ref(&task).cast_mut().cast(),
            run,
        )
    }
}
#[cfg(not(target_os = "macos"))]
use crew::apply;
/// Threads that stay for the next call, because starting some takes longer than many a task.
/// The queues of macOS have their own.
#[cfg(any(test, not(target_os = "macos")))]
mod crew {
    use std::any::Any;
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::sync::{Condvar, Mutex, MutexGuard};
    struct Call<'a> {
        task: super::Task<'a>,
        count: usize,
        next: AtomicUsize,
        /// Threads at work besides the one that called. Only changes under the lock.
        helpers: AtomicUsize,
        failure: Mutex<Option<Box<dyn Any + Send>>>,
    }
    impl Call<'_> {
        fn work(&self) {
            loop {
                let i = self.next.fetch_add(1, Relaxed);
                if i >= self.count {
                    return;
                }
                (self.task)(i)
            }
        }
    }
    struct Place(*const Call<'static>);
    // SAFETY: a call can be shared, and `Crew` tells how long it stays.
    unsafe impl Send for Place {}
    struct Crew {
        /// Calls, and how many threads each still wants. A call does not end before it is
        /// taken out of here and nobody helps with it any more.
        open: Vec<(Place, usize)>,
        threads: usize,
        waiting: usize,
    }
    static CREW: Mutex<Crew> = Mutex::new(Crew {
        open: vec![],
        threads: 0,
        waiting: 0,
    });
    static WORK: Condvar = Condvar::new();
    static DONE: Condvar = Condvar::new();
    fn lock() -> MutexGuard<'static, Crew> {
        CREW.lock().unwrap()
    }
    /// Ends the call, also when the task panics.
    struct End<'a, 'b>(&'a Call<'b>);
    impl Drop for End<'_, '_> {
        fn drop(&mut self) {
            let this = std::ptr::from_ref(self.0).cast();
            let mut crew = lock();
            crew.open.retain(|(place, _)| place.0 != this);
            while self.0.helpers.load(Relaxed) > 0 {
                crew = DONE.wait(crew).unwrap()
            }
        }
    }
    pub fn apply(count: usize, task: super::Task) {
        let most = super::available();
        if count <= 1 || most <= 1 {
            return (0..count).for_each(task);
        }
        let call = Call {
            task,
            count,
            next: AtomicUsize::new(0),
            helpers: AtomicUsize::new(0),
            failure: Mutex::new(None),
        };
        let wanted = count.min(most) - 1;
        let end = End(&call);
        let mut crew = lock();
        let place = Place(std::ptr::from_ref(&call).cast());
        crew.open.push((place, wanted));
        for _ in crew.waiting..wanted.min(most - 1 - crew.threads + crew.waiting) {
            let new = std::thread::Builder::new().name("tai-worker".into());
            crew.threads += usize::from(new.spawn(help).is_ok())
        }
        let wake = wanted.min(crew.waiting);
        drop(crew);
        for _ in 0..wake {
            WORK.notify_one()
        }
        call.work();
        drop(end);
        if let Some(e) = call.failure.into_inner().unwrap() {
            resume_unwind(e)
        }
    }
    fn help() {
        let mut crew = lock();
        loop {
            let Some((place, more)) = crew.open.first_mut() else {
                crew.waiting += 1;
                crew = WORK.wait(crew).unwrap();
                crew.waiting -= 1;
                continue;
            };
            // SAFETY: it is still in the list, and from now on somebody helps.
            let call = unsafe { &*place.0 };
            call.helpers.fetch_add(1, Relaxed);
            *more -= 1;
            if *more == 0 {
                crew.open.remove(0);
            }
            drop(crew);
            if let Err(e) = catch_unwind(AssertUnwindSafe(|| call.work())) {
                *call.failure.lock().unwrap() = Some(e)
            }
            crew = lock();
            // Nothing here uses the call after the lock is free again.
            if call.helpers.fetch_sub(1, Relaxed) == 1 {
                DONE.notify_all()
            }
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn every_job_runs_once() {
            for count in [0, 1, 2, 7, 1000] {
                let done: Vec<_> = (0..count).map(|_| AtomicUsize::new(0)).collect();
                apply(count, &|i| {
                    done[i].fetch_add(1, Relaxed);
                });
                assert!(done.iter().all(|x| x.load(Relaxed) == 1), "{count}")
            }
        }
        #[test]
        fn many_calls_at_once_and_inside_each_other() {
            std::thread::scope(|s| {
                for _ in 0..6 {
                    s.spawn(|| {
                        for _ in 0..300 {
                            let sum = AtomicUsize::new(0);
                            apply(5, &|i| {
                                apply(3, &|j| {
                                    sum.fetch_add(10 * i + j, Relaxed);
                                })
                            });
                            assert_eq!(sum.load(Relaxed), 315)
                        }
                    });
                }
            });
            // Other tests use the same threads: their calls come and go, and one left behind
            // would stay. A failure must not happen under the lock they need.
            let seen = || {
                let crew = lock();
                (crew.open.is_empty(), crew.threads)
            };
            assert!(seen().1 < super::super::available());
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while !seen().0 {
                assert!(std::time::Instant::now() < end, "a call is left");
                std::thread::yield_now()
            }
        }
        #[test]
        fn a_panic_comes_back_to_the_caller() {
            for wrong in 0..4 {
                let done = AtomicUsize::new(0);
                let all = catch_unwind(AssertUnwindSafe(|| {
                    apply(4, &|i| {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        done.fetch_add(1, Relaxed);
                        assert_ne!(i, wrong, "job {i}")
                    })
                }));
                let text = all.unwrap_err();
                assert!(text.downcast_ref::<String>().unwrap().contains("job"));
                assert!(done.load(Relaxed) >= 1)
            }
            every_job_runs_once()
        }
    }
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
    share(all, available(), task)
}
/// The same on at most so many cores. Each takes the next job when it is done with one.
pub fn share<T: Send>(mut all: Vec<T>, workers: usize, task: impl Fn(T) + Sync) {
    struct Jobs<T>(*const T);
    // SAFETY: each of the values goes to one thread.
    unsafe impl<T: Send> Sync for Jobs<T> {}
    impl<T> Jobs<T> {
        /// SAFETY: only once for each number of a value.
        unsafe fn take(&self, i: usize) -> T {
            unsafe { self.0.add(i).read() }
        }
    }
    let (count, jobs) = (all.len(), Jobs(all.as_ptr()));
    // SAFETY: from now on they belong to the tasks. The vector still has the memory.
    unsafe { all.set_len(0) };
    // SAFETY: `each` gives every number below the count once.
    each(count, workers, &|i| task(unsafe { jobs.take(i) }))
}
/// Runs a task for all numbers below the count.
fn each(count: usize, workers: usize, task: Task) {
    if workers <= 1 || count <= 1 {
        return (0..count).for_each(task);
    }
    let next = AtomicUsize::new(0);
    apply(workers.min(count), &|_| {
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= count {
                return;
            }
            task(i)
        }
    })
}
/// How many values of many one core should take at a time, for work that only takes a few
/// instructions each. All of them, when several cores would not save time.
pub fn piece(len: usize, requested: usize) -> usize {
    const PIECE: usize = 32_768;
    let workers = if len < 4 * PIECE { 1 } else { limit(requested) };
    match workers {
        ..=1 => len.max(1),
        // Each core takes the next piece when it gets free, and cores differ in speed.
        _ if requested == 0 => PIECE,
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
        super::allow::read(path)?;
        let path = path.to_owned();
        if OUTSTANDING.fetch_add(1, Ordering::Relaxed) >= 8 {
            OUTSTANDING.fetch_sub(1, Ordering::Relaxed);
            return Err("await a read before starting more than 8 tasks".into());
        }
        let result = std::thread::Builder::new()
            .name("tai-read".into())
            .spawn(move || {
                if !std::fs::metadata(&path)
                    .map_err(|e| format!("{path}: {}", crate::reason(&e)))?
                    .is_file()
                {
                    return Err(format!("{path}: expected regular file"));
                }
                std::fs::read_to_string(&path).map_err(|e| format!("{path}: {}", crate::reason(&e)))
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
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_job_gets_its_own_value() {
        for (count, workers) in [(0, 4), (1, 4), (5, 1), (7, 3), (1000, 4), (3, 100)] {
            let owner = std::sync::Arc::new(());
            let all = (0..count).map(|i| (i, owner.clone())).collect();
            let done: Vec<_> = (0..count).map(|_| AtomicUsize::new(0)).collect();
            share(all, workers, |(i, _): (usize, _)| {
                done[i].fetch_add(1, Ordering::Relaxed);
            });
            assert!(done.iter().all(|x| x.load(Ordering::Relaxed) == 1));
            assert_eq!(std::sync::Arc::strong_count(&owner), 1)
        }
    }
}
