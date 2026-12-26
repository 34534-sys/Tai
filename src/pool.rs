// Memory for small blocks of the thread that runs the program. Texts, structs and small
// arrays come and go all the time, and asking the system for each of them can take longer
// than the work itself. Here a freed block waits for the next one of its size, so both
// are a few steps, which machine code can also do itself.
//
// The blocks come from one range of addresses, which tells them from those of the system.
// The range takes real memory only where it was used. Larger blocks and those of other
// threads still come from the system. Another thread may free a block of this one: it puts
// it aside, and the owner finds it when a list is empty.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    ptr::null_mut,
    sync::atomic::{
        AtomicBool, AtomicPtr, AtomicUsize,
        Ordering::{Acquire, Relaxed, Release},
    },
};

/// Sizes are rounded up to this, which is also how blocks are aligned.
pub const STEP: usize = 16;
/// The largest block, in steps.
pub const MOST: usize = 32;
const LARGEST: usize = STEP * MOST;
/// New memory for a size is taken in pieces of about so many bytes.
const PIECE: usize = 1024;

/// A free block has the address of the next one.
struct Free {
    next: *mut Free,
}
struct Lists {
    /// Free blocks by their size. Only the owner uses them, as all of the next three.
    free: [AtomicPtr<Free>; MOST + 1],
    /// Where memory is that no block has used.
    at: AtomicUsize,
    /// The thread, or zero as long as there is none.
    owner: AtomicUsize,
    /// The range so far, and whether it can get no longer.
    start: AtomicUsize,
    size: AtomicUsize,
    full: AtomicBool,
    /// What other threads have freed.
    aside: [AtomicPtr<Free>; MOST + 1],
}
static ALL: Lists = Lists {
    free: [const { AtomicPtr::new(null_mut()) }; MOST + 1],
    at: AtomicUsize::new(0),
    owner: AtomicUsize::new(0),
    start: AtomicUsize::new(0),
    size: AtomicUsize::new(0),
    full: AtomicBool::new(false),
    aside: [const { AtomicPtr::new(null_mut()) }; MOST + 1],
};

/// How many blocks were made, for tests.
#[cfg(test)]
static CUT: AtomicUsize = AtomicUsize::new(0);

/// A number that no other running thread has.
#[inline(always)]
fn thread() -> usize {
    // The register for the data of a thread takes one step to read.
    #[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
    {
        let x: usize;
        // SAFETY: it only reads a register.
        unsafe {
            std::arch::asm!("mrs {}, tpidrro_el0", out(reg) x, options(nomem, nostack, preserves_flags))
        };
        // The lowest bits once were the number of the CPU.
        x & !7
    }
    #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
    {
        let x: usize;
        // SAFETY: the first word there is its own address.
        unsafe {
            std::arch::asm!("mov {}, fs:[0]", out(reg) x, options(nostack, preserves_flags, readonly))
        };
        x
    }
    #[cfg(all(target_arch = "x86_64", windows))]
    {
        let x: usize;
        // SAFETY: the address of the block of the thread is there.
        unsafe {
            std::arch::asm!("mov {}, gs:[0x30]", out(reg) x, options(nostack, preserves_flags, readonly))
        };
        x
    }
    #[cfg(not(any(
        all(target_arch = "aarch64", target_vendor = "apple"),
        all(target_arch = "x86_64", target_os = "linux"),
        all(target_arch = "x86_64", windows)
    )))]
    {
        thread_local! {
            static HERE: u8 = const { 1 };
        }
        HERE.try_with(|x| std::ptr::from_ref(x).addr()).unwrap_or(1)
    }
}
#[inline(always)]
fn mine() -> bool {
    ALL.owner.load(Relaxed) == thread()
}
#[inline(always)]
fn from_here(block: *mut u8, layout: Layout) -> bool {
    let far = block.addr().wrapping_sub(ALL.start.load(Relaxed));
    layout.size() <= LARGEST && far < ALL.size.load(Relaxed)
}

/// From now on small blocks of this thread come from the range, unless another thread has it
/// or the system does not give so many addresses.
pub fn own() -> bool {
    if ALL
        .owner
        .compare_exchange(0, thread(), Acquire, Relaxed)
        .is_err()
    {
        return mine();
    }
    if ALL.size.load(Relaxed) == 0 && !extend() {
        ALL.owner.store(0, Release);
        return false;
    }
    true
}
/// The address of the list of free blocks for sizes of 0, 1, 2 and more steps. Machine code
/// of this thread may take the first block from a list, or put one in front.
#[allow(dead_code)]
pub fn lists() -> Option<usize> {
    mine().then(|| (&raw const ALL.free).expose_provenance())
}
/// A block of this many steps when its list is empty. Null when there is no memory.
#[cold]
#[inline(never)]
pub fn more(steps: usize) -> *mut u8 {
    let size = steps * STEP;
    let aside = ALL.aside[steps].swap(null_mut(), Acquire);
    if !aside.is_null() {
        // SAFETY: the other thread has written the address of the next one.
        ALL.free[steps].store(unsafe { (*aside).next }, Relaxed);
        return aside.cast();
    }
    let count = (PIECE / size).max(1);
    let at = ALL.at.load(Relaxed);
    let end = ALL.start.load(Relaxed) + ALL.size.load(Relaxed);
    if end - at < count * size && !extend() {
        // From the system, which takes it back because it is outside.
        let layout = Layout::from_size_align(size, STEP).expect("a small size");
        // SAFETY: the size is not zero.
        return unsafe { System.alloc(layout) };
    }
    ALL.at.store(at + count * size, Relaxed);
    #[cfg(test)]
    CUT.fetch_add(count, Relaxed);
    let block = |i: usize| std::ptr::with_exposed_provenance_mut::<Free>(at + i * size);
    for i in 1..count {
        let next = if i + 1 < count {
            block(i + 1)
        } else {
            null_mut()
        };
        // SAFETY: nobody has used this memory, and it is large enough for all blocks.
        unsafe { block(i).write(Free { next }) }
    }
    let rest = if count > 1 { block(1) } else { null_mut() };
    ALL.free[steps].store(rest, Relaxed);
    block(0).cast()
}
#[inline(always)]
fn take(steps: usize) -> *mut u8 {
    let list = &ALL.free[steps];
    let first = list.load(Relaxed);
    if first.is_null() {
        return more(steps);
    }
    // SAFETY: a block in the list is free and has the address of the next one.
    list.store(unsafe { (*first).next }, Relaxed);
    first.cast()
}
/// SAFETY: the block has this size, and nobody uses it any more.
#[inline(always)]
unsafe fn give(block: *mut Free, steps: usize) {
    let list = &ALL.free[steps];
    // SAFETY: as promised.
    unsafe { (*block).next = list.load(Relaxed) }
    list.store(block, Relaxed)
}
/// The same from another thread.
#[cold]
#[inline(never)]
unsafe fn put_aside(block: *mut Free, steps: usize) {
    let list = &ALL.aside[steps];
    let mut first = list.load(Relaxed);
    loop {
        // SAFETY: as promised.
        unsafe { (*block).next = first }
        match list.compare_exchange_weak(first, block, Release, Relaxed) {
            Ok(_) => return,
            Err(now) => first = now,
        }
    }
}
/// Makes the range longer.
fn extend() -> bool {
    if ALL.full.load(Relaxed) {
        return false;
    }
    let (start, size) = (ALL.start.load(Relaxed), ALL.size.load(Relaxed));
    if size > 0 {
        let more = system::longer(start, size);
        ALL.size.store(size + more.unwrap_or(0), Relaxed);
        ALL.full.store(more.is_none(), Relaxed);
        return more.is_some();
    }
    let Some((start, size)) = system::range() else {
        return false;
    };
    ALL.at.store(start, Relaxed);
    ALL.start.store(start, Relaxed);
    ALL.size.store(size, Relaxed);
    true
}

/// Blocks of at least this size for items of 8 bytes and more can lose their front. The address
/// where the memory of the system begins is as far in front of the block as the word before it
/// says. Others have no such word: the GPU wants numbers of 4 bytes at the start of a page.
const LONG: usize = 4 << 10;
const FRONT: usize = STEP;
#[inline(always)]
fn has_front(layout: Layout) -> bool {
    layout.size() >= LONG && matches!(layout.align(), 8 | STEP)
}
/// What the system gives for a block of this size. None: no memory is that large.
fn with_front(size: usize) -> Option<Layout> {
    Layout::from_size_align(size.checked_add(FRONT)?, STEP).ok()
}
/// Memory for a long block, from one of the functions of the system.
#[inline(always)]
unsafe fn long(size: usize, get: unsafe fn(&System, Layout) -> *mut u8) -> *mut u8 {
    match with_front(size) {
        // SAFETY: the size is not zero.
        Some(layout) => unsafe { behind_front(get(&System, layout)) },
        None => null_mut(),
    }
}
/// SAFETY: `memory` is null or has room for so many bytes and a block.
unsafe fn behind_front(memory: *mut u8) -> *mut u8 {
    if memory.is_null() {
        return memory;
    }
    // SAFETY: as promised.
    unsafe {
        let block = memory.add(FRONT);
        block.cast::<usize>().sub(1).write(FRONT);
        block
    }
}
/// How far the memory of the system begins before a block that has a front.
/// SAFETY: it has one.
unsafe fn front(block: *mut u8) -> usize {
    // SAFETY: as promised.
    unsafe { block.cast::<usize>().sub(1).read() }
}
#[cold]
#[inline(never)]
unsafe fn free_long(block: *mut u8, layout: Layout) {
    // SAFETY: the block and what is in front of it are all that the system gave.
    unsafe {
        let front = front(block);
        let all = Layout::from_size_align_unchecked(front + layout.size(), STEP);
        System.dealloc(block.sub(front), all)
    }
}
/// Takes items from the front of a vector without moving the others, as long as that needs no
/// more than three times the memory of what is left. Otherwise nothing changes and it is false.
pub fn skip<T>(v: &mut Vec<T>, count: usize) -> bool {
    let item = size_of::<T>();
    if item < 8 || count == 0 || count > v.len() {
        return false;
    }
    let (gone, left) = (count * item, (v.capacity() - count) * item);
    let moved = (v.len() - count) * item;
    // Moving little is quicker.
    if moved < LONG || !has_front(Layout::array::<T>(v.capacity() - count).unwrap()) {
        return false;
    }
    let start = v.as_mut_ptr();
    // SAFETY: the capacity was larger than what is left, so the block has a front. The items
    // go away once, and the vector does not know of them any more when they do.
    unsafe {
        let front = front(start.cast());
        if front + gone > 3 * left {
            return false;
        }
        let (len, room) = (v.len(), v.capacity());
        std::mem::forget(std::mem::take(v));
        let new = start.add(count);
        *v = Vec::from_raw_parts(new, len - count, room - count);
        std::ptr::slice_from_raw_parts_mut(start, count).drop_in_place();
        new.cast::<usize>().sub(1).write(front + gone)
    }
    true
}

pub struct Pool;
// SAFETY: blocks of the range are given out once until they come back, have at least the size
// that was asked for and are aligned to STEP. All others are those of the system.
unsafe impl GlobalAlloc for Pool {
    // Out of line, because the program has thousands of places that need memory.
    #[inline(never)]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() <= LARGEST && layout.align() <= STEP && mine() {
            return take(layout.size().div_ceil(STEP));
        }
        // SAFETY: as for the caller.
        unsafe {
            if has_front(layout) {
                return long(layout.size(), System::alloc);
            }
            System.alloc(layout)
        }
    }
    #[inline(never)]
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: as for the caller. The size tells the list.
        unsafe {
            if !from_here(block, layout) {
                if has_front(layout) {
                    return free_long(block, layout);
                }
                return System.dealloc(block, layout);
            }
            let steps = layout.size().div_ceil(STEP);
            #[expect(clippy::cast_ptr_alignment, reason = "blocks are aligned to STEP")]
            let block = block.cast::<Free>();
            if mine() {
                give(block, steps)
            } else {
                put_aside(block, steps)
            }
        }
    }
    #[inline(never)]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as for the caller. Large memory from the system is zero already.
        unsafe {
            if has_front(layout) {
                return long(layout.size(), System::alloc_zeroed);
            }
            if layout.size() > LARGEST {
                return System.alloc_zeroed(layout);
            }
            let new = self.alloc(layout);
            if !new.is_null() {
                new.write_bytes(0, layout.size())
            }
            new
        }
    }
    #[inline(never)]
    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: as for the caller.
        unsafe {
            if !from_here(block, layout) {
                let wanted = Layout::from_size_align_unchecked(size, layout.align());
                match (has_front(layout), has_front(wanted)) {
                    (false, false) => return System.realloc(block, layout, size),
                    (true, true) if front(block) == FRONT => {
                        let (Some(old), Some(new)) = (with_front(layout.size()), with_front(size))
                        else {
                            return null_mut();
                        };
                        return behind_front(System.realloc(block.sub(FRONT), old, new.size()));
                    }
                    _ => {}
                }
            } else if size.div_ceil(STEP) == layout.size().div_ceil(STEP) {
                return block;
            }
            let new = self.alloc(Layout::from_size_align_unchecked(size, layout.align()));
            if !new.is_null() {
                std::ptr::copy_nonoverlapping(block, new, size.min(layout.size()));
                self.dealloc(block, layout)
            }
            new
        }
    }
}

#[cfg(unix)]
mod system {
    use std::ffi::{c_int, c_void};
    unsafe extern "C" {
        fn mmap(
            at: *mut c_void,
            size: usize,
            access: c_int,
            kind: c_int,
            file: c_int,
            from: i64,
        ) -> *mut c_void;
        fn munmap(at: *mut c_void, size: usize) -> c_int;
    }
    const APPLE: bool = cfg!(target_vendor = "apple");
    /// New addresses, which take no memory before they are used. They are where they should
    /// be if that place is free.
    fn addresses(at: usize, size: usize) -> Option<usize> {
        const READ_WRITE: c_int = 3;
        const PRIVATE: c_int = 2;
        // Not from a file, and without memory set aside.
        const NEW: c_int = if APPLE { 0x1000 | 0x40 } else { 0x20 | 0x4000 };
        let at = std::ptr::without_provenance_mut(at);
        // SAFETY: a new mapping, which replaces nothing.
        let new = unsafe { mmap(at, size, READ_WRITE, PRIVATE | NEW, -1, 0) };
        let new = new.expose_provenance();
        (new != usize::MAX && new != 0).then_some(new)
    }
    pub fn range() -> Option<(usize, usize)> {
        if APPLE {
            // Every GB makes the end of a program a little slower, so there is one, in a
            // place with much room behind it.
            let size = 1 << 30;
            return Some((addresses(0x3000_0000_0000, size)?, size));
        }
        // A program may have a limit for its addresses.
        let sizes = (28..=36).rev().map(|n| 1 << n);
        sizes.into_iter().find_map(|n| Some((addresses(0, n)?, n)))
    }
    /// As much again, if nothing else is there.
    pub fn longer(start: usize, size: usize) -> Option<usize> {
        let end = start + size;
        let new = addresses(end, size)?;
        if new != end {
            give_back(new, size);
            return None;
        }
        Some(size)
    }
    /// Only for addresses that nobody uses.
    pub fn give_back(start: usize, size: usize) {
        // SAFETY: as promised.
        unsafe { munmap(std::ptr::with_exposed_provenance_mut(start), size) };
    }
}
// All memory is that of the page.
#[cfg(target_arch = "wasm32")]
mod system {
    pub fn range() -> Option<(usize, usize)> {
        None
    }
    pub fn longer(_: usize, _: usize) -> Option<usize> {
        None
    }
}
#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    unsafe extern "system" {
        fn VirtualAlloc(at: *mut c_void, size: usize, kind: u32, access: u32) -> *mut c_void;
    }
    const RANGE: usize = 64 << 30;
    /// Memory is asked for in parts of this size.
    const PART: usize = 1 << 20;
    fn addresses(at: usize, size: usize, kind: u32) -> Option<usize> {
        const READ_WRITE: u32 = 4;
        let at = std::ptr::with_exposed_provenance_mut(at);
        // SAFETY: new addresses, or a part of those from before that nobody uses yet.
        let new = unsafe { VirtualAlloc(at, size, kind, READ_WRITE) };
        (!new.is_null()).then(|| new.expose_provenance())
    }
    pub fn range() -> Option<(usize, usize)> {
        const RESERVE: u32 = 0x2000;
        let start = addresses(0, RANGE, RESERVE)?;
        Some((start, longer(start, 0)?))
    }
    pub fn longer(start: usize, size: usize) -> Option<usize> {
        const COMMIT: u32 = 0x1000;
        if size + PART > RANGE {
            return None;
        }
        addresses(start + size, PART, COMMIT).map(|_| PART)
    }
}

#[cfg(test)]
pub mod tests;
