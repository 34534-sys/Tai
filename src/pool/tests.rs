// The pool of the unit tests. One thread at a time has it, as in a program.
use super::*;
use std::{
    cell::Cell,
    collections::BTreeSet,
    sync::{Mutex, PoisonError},
};

thread_local! {
    static HERE: Cell<bool> = const { Cell::new(false) };
}
/// Does the work on a thread with enough room for deep programs.
pub fn deep<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    let deep = std::thread::Builder::new().stack_size(256 << 20);
    // `join` also waits for what a thread frees at its end.
    let answer = std::thread::scope(|s| deep.spawn_scoped(s, work).unwrap().join());
    answer.unwrap_or_else(|e| std::panic::resume_unwind(e))
}
/// The same on a thread that owns the pool. The answer is copied, so that nothing from the
/// pool is left when the next test has it.
pub fn with_pool<T: Clone + Send>(work: impl FnOnce() -> T + Send) -> T {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let _end = End;
    let answer = deep(|| {
        assert!(own(), "nobody else has the pool");
        HERE.set(true);
        work()
    });
    answer.clone()
}
struct End;
impl Drop for End {
    fn drop(&mut self) {
        ALL.owner.store(0, Release)
    }
}
/// Runs something as if this thread did not have the pool.
pub fn without_pool<T>(work: impl FnOnce() -> T) -> T {
    if !HERE.get() {
        return work();
    }
    let owner = ALL.owner.swap(0, Relaxed);
    let answer = work();
    ALL.owner.store(owner, Relaxed);
    answer
}
/// How many blocks of the range are in use, if this thread has the pool.
pub fn used() -> isize {
    if !HERE.get() {
        return 0;
    }
    let cut = CUT.load(Relaxed);
    let mut free = 0;
    for list in ALL.free.iter().chain(&ALL.aside) {
        let mut next = list.load(Acquire);
        while !next.is_null() {
            free += 1;
            assert!(free <= cut, "a block is in a list twice");
            assert!(inside(next.addr()), "a free block was written to");
            // SAFETY: blocks in the lists are free, and nobody changes them now.
            next = unsafe { (*next).next }
        }
    }
    (cut - free) as isize
}
pub fn inside(at: usize) -> bool {
    let start = ALL.start.load(Relaxed);
    (start..start + ALL.size.load(Relaxed)).contains(&at) && at.is_multiple_of(STEP)
}

fn random(seed: &mut u64) -> usize {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed >> 20) as usize
}
struct Block {
    at: *mut u8,
    layout: Layout,
    mark: u8,
}
impl Block {
    fn new(size: usize, align: usize, mark: u8) -> Self {
        let layout = Layout::from_size_align(size, align).unwrap();
        // SAFETY: the size is not zero.
        let at = unsafe { Pool.alloc(layout) };
        assert!(!at.is_null() && at.addr().is_multiple_of(align));
        let new = Self { at, layout, mark };
        new.fill();
        new
    }
    fn fill(&self) {
        // SAFETY: the block has this size.
        unsafe { self.at.write_bytes(self.mark, self.layout.size()) }
    }
    fn whole(&self, size: usize) -> bool {
        // SAFETY: the block has at least this size, and all of it was written.
        let all = unsafe { std::slice::from_raw_parts(self.at, size) };
        all.iter().all(|x| *x == self.mark)
    }
    fn resize(&mut self, size: usize) {
        let kept = size.min(self.layout.size());
        // SAFETY: the block came with this layout.
        self.at = unsafe { Pool.realloc(self.at, self.layout, size) };
        assert!(!self.at.is_null() && self.whole(kept));
        self.layout = Layout::from_size_align(size, self.layout.align()).unwrap();
        self.fill()
    }
    fn free(self) {
        assert!(self.whole(self.layout.size()), "somebody else wrote here");
        // SAFETY: the block came with this layout.
        unsafe { Pool.dealloc(self.at, self.layout) }
    }
}
// SAFETY: only one thread at a time has the block.
unsafe impl Send for Block {}

#[test]
fn long_arrays_lose_their_front() {
    use std::{collections::VecDeque, rc::Rc};
    fn check<T: Clone + PartialEq + std::fmt::Debug>(make: impl Fn(usize) -> T) {
        let (mut ours, mut theirs) = (Vec::new(), VecDeque::new());
        let mut seed = 6123;
        let (mut skipped, mut most) = (0, 0);
        for turn in 0..300 {
            // Longer and shorter again, with some values going from the front each time.
            let more = random(&mut seed) % if turn / 50 % 2 == 0 { 900 } else { 100 };
            for i in 0..more {
                ours.push(make(turn * 1000 + i));
                theirs.push_back(make(turn * 1000 + i));
            }
            let mut left = random(&mut seed) % 400;
            while left > 0 && !ours.is_empty() {
                let count = (1 + random(&mut seed) % 40).min(ours.len());
                if skip(&mut ours, count) {
                    skipped += 1
                } else {
                    ours.drain(..count);
                }
                theirs.drain(..count);
                left = left.saturating_sub(count)
            }
            if turn % 7 == 0 {
                ours.shrink_to_fit()
            }
            assert!(ours.iter().eq(theirs.iter()), "{turn}");
            most = most.max(ours.len());
            if turn % 11 == 0 {
                let copy = ours.clone();
                ours = copy
            }
        }
        assert!(skipped > 500 && most > 5000, "{skipped} {most}");
        // Down to nothing, where all of it is given back on the way.
        while !ours.is_empty() {
            if !skip(&mut ours, 1) {
                ours.remove(0);
            }
            theirs.pop_front();
            assert_eq!(ours.first(), theirs.front())
        }
    }
    check(|i| i as i64);
    check(|i| [i as u64, 1, 2, 3]);
    let one = Rc::new(5);
    check(|_| one.clone());
    check(|i| Some(format!("{i} is a text")));
    assert_eq!(Rc::strong_count(&one), 1, "each value goes away once");
    let mut short = vec![1i64; 100];
    assert!(!skip(&mut short, 1));
    assert!(!skip(&mut vec![true; 100_000], 1));
    let mut long = vec![7i64; 100_000];
    assert!(!skip(&mut long, 99_999) && !skip(&mut long, 100_001) && !skip(&mut long, 0));
    // Memory in front does not stay with little that is left.
    let mut kept = 0;
    while skip(&mut long, 1000) {
        kept += 1
    }
    assert_eq!(kept, 74);
    // The last ones can still grow, and zeros are zeros.
    long.extend(0..100_000);
    assert_eq!((long.len(), long[25_999], long[26_000]), (126_000, 7, 0));
    assert!(
        Vec::<u64>::new()
            .try_reserve_exact((isize::MAX / 8) as usize)
            .is_err()
    );
    let zeros = vec![0u64; 10_000];
    assert!(zeros.iter().all(|x| *x == 0));
}
#[test]
fn blocks_keep_what_is_in_them() {
    with_pool(|| {
        let before = used();
        let mut seed = 88172645463325252;
        let mut all: Vec<Block> = vec![];
        for i in 0..60_000 {
            let n = random(&mut seed);
            let most = [600, 600, 3000, 20_000][n % 4];
            let size = 1 + random(&mut seed) % most;
            match n % 7 {
                0..3 => {
                    let align = 1 << (random(&mut seed) % 7);
                    all.push(Block::new(size, align, i as u8))
                }
                3 if !all.is_empty() => {
                    let i = random(&mut seed) % all.len();
                    all[i].resize(size)
                }
                _ if !all.is_empty() => {
                    let i = random(&mut seed) % all.len();
                    all.swap_remove(i).free()
                }
                _ => (),
            }
        }
        assert!(all.iter().any(|x| inside(x.at.addr())));
        assert!(all.iter().any(|x| !inside(x.at.addr())));
        all.into_iter().for_each(Block::free);
        assert_eq!(used(), before);
        // SAFETY: the block is given back with the layout it came with.
        unsafe {
            let layout = Layout::from_size_align(100, 8).unwrap();
            let dirty = Block::new(100, 8, 7);
            dirty.free();
            let new = Pool.alloc_zeroed(layout);
            assert!((0..100).all(|i| *new.add(i) == 0));
            Pool.dealloc(new, layout)
        }
    })
}
#[test]
fn other_threads_use_the_system_and_give_back() {
    with_pool(|| {
        let blocks = || (0..500).map(|i| Block::new(40, 8, i as u8));
        // Other tests may have left many free blocks of this size.
        let left: Vec<_> = blocks().chain(blocks()).collect();
        let first: Vec<_> = blocks().collect();
        let mut places: BTreeSet<_> = first.iter().map(|x| x.at.addr()).collect();
        assert!(places.iter().all(|&x| inside(x)));
        left.into_iter().for_each(Block::free);
        let theirs = std::thread::scope(|s| {
            let work = || {
                assert!(!own() && lists().is_none());
                first.into_iter().for_each(Block::free);
                blocks().collect::<Vec<_>>()
            };
            s.spawn(work).join().unwrap()
        });
        assert!(theirs.iter().all(|x| !inside(x.at.addr())));
        theirs.into_iter().for_each(Block::free);
        // Free blocks come first, then those from the other thread, then new memory.
        let mut again = Vec::with_capacity(1000);
        let cut = CUT.load(Relaxed);
        while !places.is_empty() {
            let block = Block::new(40, 8, 1);
            places.remove(&block.at.addr());
            again.push(block);
            assert_eq!(CUT.load(Relaxed), cut, "{} never came back", places.len());
        }
        again.into_iter().for_each(Block::free)
    })
}
#[test]
fn the_range_gets_longer() {
    with_pool(|| {
        let before = ALL.at.load(Relaxed);
        let near_the_end = || {
            let end = ALL.start.load(Relaxed) + ALL.size.load(Relaxed);
            // Never back to where blocks are, which are there if it got no longer.
            ALL.at.fetch_max(end - 2 * PIECE, Relaxed);
            end
        };
        let many = || {
            (0..200)
                .map(|i| Block::new(500, 8, i as u8))
                .collect::<Vec<_>>()
        };
        let end = near_the_end();
        let all = many();
        // Elsewhere something may be there already.
        if cfg!(any(target_vendor = "apple", windows)) {
            assert!(all.iter().all(|x| inside(x.at.addr())));
            assert!(all.iter().any(|x| x.at.addr() >= end));
        }
        all.into_iter().for_each(Block::free);
        // When it cannot, the system has more.
        near_the_end();
        ALL.full.store(true, Relaxed);
        let all: Vec<_> = many().into_iter().chain(many()).chain(many()).collect();
        assert!(all.iter().any(|x| !inside(x.at.addr())));
        all.into_iter().for_each(Block::free);
        ALL.full.store(false, Relaxed);
        // Everything between is still new.
        ALL.at.store(before, Relaxed)
    })
}
#[cfg(unix)]
#[test]
fn a_range_ends_before_the_next_one() {
    with_pool(|| {
        let (start, size) = system::range().expect("addresses");
        let next = system::longer(start, size);
        assert!(next.is_none_or(|n| n == size));
        if next.is_some() {
            // Now something is there.
            assert_eq!(system::longer(start, size), None);
            system::give_back(start + size, size)
        }
        system::give_back(start, size)
    })
}
