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
    // macOS counts bytes, the others count kilobytes.
    let unit = if cfg!(target_vendor = "apple") {
        1.
    } else {
        1024.
    };
    Ok((
        ExitStatus::from_raw(status),
        ms(usage.ru_utime) + ms(usage.ru_stime),
        usage.ru_maxrss as f64 * unit,
    ))
}
#[cfg(windows)]
fn finish(child: &mut Child) -> io::Result<(ExitStatus, f64, f64)> {
    use std::os::windows::io::AsRawHandle;
    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        size: u32,
        faults: u32,
        peak_working_set: usize,
        others: [usize; 7],
    }
    unsafe extern "system" {
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            out: *mut Memory,
            size: u32,
        ) -> i32;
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
