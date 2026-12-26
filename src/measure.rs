// Run one program to its end and report what it cost. The only file that asks the
// system for memory and CPU numbers, because every system answers differently.
use std::{
    io,
    process::{Child, ChildStderr, ChildStdout, Command, ExitStatus, Stdio},
    time::Instant,
};
#[derive(Clone, Copy, Debug)]
pub struct Usage {
    /// Milliseconds from start to exit.
    pub time: f64,
    /// Milliseconds of work on all cores.
    pub cpu: f64,
    /// Largest number of bytes in use at once.
    pub memory: f64,
}
pub struct Finished<A, B> {
    pub status: ExitStatus,
    pub usage: Usage,
    pub out: A,
    pub err: B,
}
/// `out` and `err` read the pipes on their own threads, so a full pipe never blocks the program.
pub fn run<A: Send, B: Send>(
    command: &mut Command,
    out: impl FnOnce(ChildStdout) -> A + Send,
    err: impl FnOnce(ChildStderr) -> B + Send,
) -> io::Result<Finished<A, B>> {
    let start = Instant::now();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let pipes = (child.stdout.take(), child.stderr.take());
    let (Some(stdout), Some(stderr)) = pipes else {
        return Err(io::Error::other("no output pipe"));
    };
    std::thread::scope(|s| {
        let out = s.spawn(|| out(stdout));
        let err = s.spawn(|| err(stderr));
        let (status, cpu, memory) = finish(&mut child)?;
        let time = start.elapsed().as_secs_f64() * 1000.;
        let lost = |_| io::Error::other("output reader failed");
        Ok(Finished {
            status,
            usage: Usage { time, cpu, memory },
            out: out.join().map_err(lost)?,
            err: err.join().map_err(lost)?,
        })
    })
}
// macOS counts bytes, the others count kilobytes.
#[cfg(unix)]
const UNIT: f64 = if cfg!(target_vendor = "apple") {
    1.
} else {
    1024.
};
/// The largest number of bytes that this process has had at once.
#[cfg(unix)]
pub fn own_memory() -> Option<f64> {
    // SAFETY: rusage is plain numbers, for which all zeroes is a valid value.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: the pointer is valid for the call.
    let done = unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    (done == 0).then_some(usage.ru_maxrss as f64 * UNIT)
}
/// Writes a last message and ends this process at once, without waiting for other threads.
#[cfg(unix)]
pub fn give_up(message: &str) -> ! {
    // SAFETY: the text is valid for the call, and nothing runs after `_exit`.
    unsafe {
        libc::write(2, message.as_ptr().cast(), message.len());
        libc::_exit(1)
    }
}
#[cfg(unix)]
fn finish(child: &mut Child) -> io::Result<(ExitStatus, f64, f64)> {
    use std::os::unix::process::ExitStatusExt;
    let pid = child.id() as libc::pid_t;
    let mut status = 0;
    // SAFETY: rusage is plain numbers, for which all zeroes is a valid value.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call. `child` is never waited on again,
    // so its process id cannot have been reused.
    while unsafe { libc::wait4(pid, &mut status, 0, &mut usage) } != pid {
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
    let ms = |t: libc::timeval| t.tv_sec as f64 * 1000. + t.tv_usec as f64 / 1000.;
    Ok((
        ExitStatus::from_raw(status),
        ms(usage.ru_utime) + ms(usage.ru_stime),
        usage.ru_maxrss as f64 * UNIT,
    ))
}
#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct Memory {
    size: u32,
    faults: u32,
    peak_working_set: usize,
    others: [usize; 7],
}
#[cfg(windows)]
unsafe extern "system" {
    fn K32GetProcessMemoryInfo(process: *mut std::ffi::c_void, out: *mut Memory, size: u32) -> i32;
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn TerminateProcess(process: *mut std::ffi::c_void, code: u32) -> i32;
}
/// The largest number of bytes that this process has had at once.
#[cfg(windows)]
pub fn own_memory() -> Option<f64> {
    let size = size_of::<Memory>() as u32;
    let mut memory = Memory {
        size,
        ..Memory::default()
    };
    // SAFETY: the pointer is valid for the call, and this handle needs no closing.
    let done = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut memory, size) };
    (done != 0).then_some(memory.peak_working_set as f64)
}
/// Writes a last message and ends this process at once, without waiting for other threads.
#[cfg(windows)]
pub fn give_up(message: &str) -> ! {
    use std::io::Write as _;
    let _ = std::io::stderr().write_all(message.as_bytes());
    // SAFETY: ends this process, so nothing runs after it.
    unsafe { TerminateProcess(GetCurrentProcess(), 1) };
    std::process::abort()
}
#[cfg(windows)]
fn finish(child: &mut Child) -> io::Result<(ExitStatus, f64, f64)> {
    use std::os::windows::io::AsRawHandle;
    unsafe extern "system" {
        fn GetProcessTimes(
            process: *mut std::ffi::c_void,
            created: *mut [u32; 2],
            exited: *mut [u32; 2],
            kernel: *mut [u32; 2],
            user: *mut [u32; 2],
        ) -> i32;
    }
    let status = child.wait()?;
    // `child` keeps the handle open, so the numbers outlive the process.
    let process = child.as_raw_handle();
    let size = size_of::<Memory>() as u32;
    let mut memory = Memory {
        size,
        ..Memory::default()
    };
    let [mut created, mut exited, mut kernel, mut user] = [[0u32; 2]; 4];
    // SAFETY: the handle is open and every pointer is valid for the call.
    // Memory matches PROCESS_MEMORY_COUNTERS and [u32; 2] matches FILETIME.
    let known = unsafe {
        K32GetProcessMemoryInfo(process, &mut memory, size) != 0
            && GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) != 0
    };
    if !known {
        return Err(io::Error::last_os_error());
    }
    // Low half first, in units of 100 ns.
    let ms = |[low, high]: [u32; 2]| (u64::from(high) << 32 | u64::from(low)) as f64 / 10_000.;
    Ok((
        status,
        ms(kernel) + ms(user),
        memory.peak_working_set as f64,
    ))
}
// A web page has no processes.
#[cfg(target_arch = "wasm32")]
pub fn own_memory() -> Option<f64> {
    None
}
#[cfg(target_arch = "wasm32")]
pub fn give_up(_: &str) -> ! {
    std::process::abort()
}
#[cfg(target_arch = "wasm32")]
fn finish(_: &mut std::process::Child) -> io::Result<(ExitStatus, f64, f64)> {
    Err(io::ErrorKind::Unsupported.into())
}
