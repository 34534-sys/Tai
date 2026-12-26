// How deep functions may call each other. Every call takes some of the memory that the system
// set aside for the thread, and a program must stop with an error before that ends. Shared by
// the interpreter and native programs.

/// The most calls inside each other.
pub const DEEPEST: usize = 10_000;
/// Set aside for the program. Only what calls use takes memory. A Mac gives its first thread no
/// more, and only that one may open windows. `build.rs` and `compiler.rs` ask for the same.
#[cfg(not(any(target_os = "macos", windows, target_arch = "wasm32")))]
const SIZE: usize = 512 << 20;
/// What built-in functions may take at the end.
const REST: usize = 4 << 20;

/// About where the stack is now.
#[inline(always)]
fn here() -> usize {
    let mark = 0u8;
    std::hint::black_box(&raw const mark).addr()
}
/// Where the calls of a thread must end.
pub struct End(usize);
impl Default for End {
    /// For this thread.
    fn default() -> Self {
        let low = system::low().unwrap_or(here().saturating_sub(1 << 20));
        Self(low + (here().saturating_sub(low) / 4).min(REST))
    }
}
impl End {
    /// Whether there is no room for another call.
    #[inline(always)]
    pub fn near(&self) -> bool {
        here() < self.0
    }
    /// Whether so many calls of code with frames of this size have room.
    pub fn after(&self, calls: usize, frame: usize) -> bool {
        here().saturating_sub(self.0) >= calls * frame
    }
}
/// Runs the program where there is enough room.
#[cfg(any(target_os = "macos", windows, target_arch = "wasm32"))]
pub fn run(program: fn()) {
    program()
}
#[cfg(not(any(target_os = "macos", windows, target_arch = "wasm32")))]
pub fn run(program: fn()) {
    // Some systems limit the addresses of a program.
    for size in [SIZE, SIZE / 8] {
        if let Ok(thread) = std::thread::Builder::new().stack_size(size).spawn(program) {
            // It has said why it panicked.
            if thread.join().is_err() {
                std::process::exit(101)
            }
            return;
        }
    }
    program()
}

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::c_void;
    unsafe extern "C" {
        fn pthread_self() -> *mut c_void;
        fn pthread_get_stackaddr_np(thread: *mut c_void) -> *mut c_void;
        fn pthread_get_stacksize_np(thread: *mut c_void) -> usize;
    }
    /// The lowest address of the stack of this thread.
    pub fn low() -> Option<usize> {
        // SAFETY: they only read what the system knows of this thread.
        let (top, size) = unsafe {
            let this = pthread_self();
            (
                pthread_get_stackaddr_np(this),
                pthread_get_stacksize_np(this),
            )
        };
        top.addr().checked_sub(size)
    }
}
#[cfg(target_os = "linux")]
mod system {
    use std::ffi::{c_int, c_void};
    /// Larger than what any Linux has there.
    type Attributes = [u64; 16];
    unsafe extern "C" {
        fn pthread_self() -> usize;
        fn pthread_getattr_np(thread: usize, all: *mut Attributes) -> c_int;
        fn pthread_attr_getstack(
            all: *const Attributes,
            low: *mut *mut c_void,
            size: *mut usize,
        ) -> c_int;
        fn pthread_attr_destroy(all: *mut Attributes) -> c_int;
    }
    /// The lowest address of the stack of this thread.
    pub fn low() -> Option<usize> {
        let mut all = [0; 16];
        let (mut low, mut size) = (std::ptr::null_mut(), 0);
        // SAFETY: there is room for the attributes, which are read only after they are there.
        let found = unsafe {
            pthread_getattr_np(pthread_self(), &mut all) == 0 && {
                let found = pthread_attr_getstack(&all, &mut low, &mut size) == 0;
                pthread_attr_destroy(&mut all);
                found
            }
        };
        found.then(|| low.addr())
    }
}
#[cfg(windows)]
mod system {
    unsafe extern "system" {
        fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
    }
    /// The lowest address of the stack of this thread.
    pub fn low() -> Option<usize> {
        let (mut low, mut high) = (0, 0);
        // SAFETY: it writes both numbers.
        unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
        Some(low)
    }
}
#[cfg(target_arch = "wasm32")]
mod system {
    /// The stack comes first in the memory of the page.
    pub fn low() -> Option<usize> {
        Some(0)
    }
}
#[cfg(not(any(
    target_os = "macos",
    target_os = "linux",
    windows,
    target_arch = "wasm32"
)))]
mod system {
    pub fn low() -> Option<usize> {
        None
    }
}
