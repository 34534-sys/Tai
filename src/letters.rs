// The text of a value. Whoever has the same text shares one block of memory with the number
// of owners, the length and the bytes, so making a short text takes one allocation.
// It also remembers how many characters it has once somebody asked, because finding a
// character in text with more than ASCII means going through it.
#[repr(transparent)]
struct Str(std::ptr::NonNull<Head>);
#[repr(C)]
struct Head {
    // First, as in an Rc.
    owners: std::cell::Cell<usize>,
    len: usize,
    /// Bytes there is room for.
    room: usize,
    /// 0: not counted. Odd: twice the number of characters and one. Else the address of
    /// `Marks`.
    count: std::cell::Cell<usize>,
}
/// Bytes of short texts, a word at a time. A call for them would take longer than the work.
mod short {
    /// The word that starts there.
    /// SAFETY: there must be that many bytes.
    #[inline(always)]
    unsafe fn read<T>(from: *const u8, at: usize) -> T {
        // SAFETY: as promised.
        unsafe { from.add(at).cast::<T>().read_unaligned() }
    }
    /// Whether two texts are the same.
    #[inline(always)]
    pub fn same(a: &[u8], b: &[u8]) -> bool {
        let count = a.len();
        if count != b.len() {
            return false;
        }
        if count > 32 {
            return a == b;
        }
        let (p, q) = (a.as_ptr(), b.as_ptr());
        // SAFETY: all words are inside of both texts. The last ones overlap.
        unsafe {
            if count >= 8 {
                let mut at = 0;
                while at + 8 < count {
                    if read::<u64>(p, at) != read::<u64>(q, at) {
                        return false;
                    }
                    at += 8
                }
                read::<u64>(p, count - 8) == read::<u64>(q, count - 8)
            } else {
                last(p, count) == last(q, count)
            }
        }
    }
    /// All bytes of a text with less than eight, which differ when the texts do.
    /// SAFETY: there must be that many bytes.
    #[inline(always)]
    unsafe fn last(from: *const u8, count: usize) -> u64 {
        // SAFETY: as promised.
        unsafe {
            if count >= 4 {
                let (first, last) = (read::<u32>(from, 0), read::<u32>(from, count - 4));
                u64::from(first) | u64::from(last) << 32
            } else if count > 0 {
                let (first, last) = (*from, *from.add(count - 1));
                u64::from(first) | u64::from(*from.add(count / 2)) << 8 | u64::from(last) << 16
            } else {
                0
            }
        }
    }
    /// Where a part, which must not be empty, starts for the first time.
    #[inline]
    pub fn find(s: &str, part: &str) -> Option<usize> {
        const EACH: u64 = 0x0101_0101_0101_0101;
        const LOW: u64 = 0x7f * EACH;
        let (all, wanted) = (s.as_bytes(), part.as_bytes());
        let more = wanted.len() - 1;
        let places = all.len().checked_sub(more)?;
        if places < 8 {
            return (0..places).find(|&at| same(&all[at..=at + more], wanted));
        }
        // Looks for the first and the last byte in eight places at once.
        let [first, last] = [wanted[0], wanted[more]].map(|c| EACH * u64::from(c));
        let (mut at, mut left) = (0, 64);
        loop {
            at = at.min(places - 8);
            // SAFETY: the last place is followed by the whole part.
            let [a, b] = unsafe { [at, at + more].map(|i| read::<u64>(all.as_ptr(), i).to_le()) };
            let other = (a ^ first) | (b ^ last);
            // The highest bit of every byte that is zero.
            let mut hits = !(((other & LOW) + LOW) | other | LOW);
            while hits != 0 {
                let i = at + hits.trailing_zeros() as usize / 8;
                if more < 2 || same(&all[i..=i + more], wanted) {
                    return Some(i);
                }
                hits &= hits - 1;
                left -= 1
            }
            if left < 0 {
                // Too many that only look right. This way takes longer to start.
                let at = (at..).find(|&i| s.is_char_boundary(i))?;
                return s[at..].find(part).map(|i| at + i);
            }
            if at + 8 >= places {
                return None;
            }
            at += 8
        }
    }
    /// All places of a part, which must not be empty, from left to right. None of them starts
    /// in the one before.
    #[inline]
    pub fn places(s: &str, part: &str, mut found: impl FnMut(usize)) {
        const EACH: u64 = 0x0101_0101_0101_0101;
        const LOW: u64 = 0x7f * EACH;
        let all = s.as_bytes();
        if part.len() > 1 || all.len() < 8 {
            let mut from = 0;
            while let Some(at) = find(&s[from..], part) {
                found(from + at);
                from += at + part.len()
            }
            return;
        }
        let wanted = EACH * u64::from(part.as_bytes()[0]);
        let mut done = 0;
        while done < all.len() {
            let at = done.min(all.len() - 8);
            // SAFETY: all eight bytes are inside.
            let other = unsafe { read::<u64>(all.as_ptr(), at) }.to_le() ^ wanted;
            // The highest bit of every byte that is zero and was not looked at before.
            let new = u64::MAX << (8 * (done - at));
            let mut hits = !(((other & LOW) + LOW) | other | LOW) & new;
            while hits != 0 {
                found(at + hits.trailing_zeros() as usize / 8);
                hits &= hits - 1
            }
            done = at + 8
        }
    }
    /// Where the next quote, backslash or control character is, or the length.
    #[inline]
    pub fn special(bytes: &[u8]) -> usize {
        const EACH: u64 = 0x0101_0101_0101_0101;
        let mut at = 0;
        while let Some(word) = bytes.get(at..at + 8) {
            let word = u64::from_le_bytes(word.try_into().unwrap());
            let below = |word: u64, n: u8| word.wrapping_sub(EACH * u64::from(n)) & !word;
            let same = |c: u8| below(word ^ (EACH * u64::from(c)), 1);
            // The lowest of these bits belongs to the first such byte.
            let hits = (below(word, b' ') | same(b'"') | same(b'\\')) & (EACH << 7);
            if hits != 0 {
                return at + hits.trailing_zeros() as usize / 8;
            }
            at += 8
        }
        let more = |b: &u8| matches!(b, b'"' | b'\\' | 0..b' ');
        let end = bytes[at..].iter().position(more);
        end.map_or(bytes.len(), |i| at + i)
    }
    /// All bits of the result depend on all bits of both.
    #[inline(always)]
    pub fn mix(a: u64, b: u64) -> u64 {
        let x = u128::from(a) * u128::from(b);
        x as u64 ^ (x >> 64) as u64
    }
    /// A number for a text, for tables that start at a random `seed`. The upper half of the
    /// bits is zero.
    #[inline(always)]
    pub fn hash(s: &str, seed: u64) -> u64 {
        let (p, count) = (s.as_ptr(), s.len());
        let mut h = seed ^ (count as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        // SAFETY: all words are inside of the text. The last ones overlap.
        let end = unsafe {
            if count >= 8 {
                let mut at = 0;
                while at + 8 < count {
                    h = mix(h ^ read::<u64>(p, at), 0xa076_1d64_78bd_642f);
                    at += 8
                }
                read::<u64>(p, count - 8)
            } else {
                last(p, count)
            }
        };
        mix(h ^ end, 0xe703_7ed1_a0b4_28db) >> 32
    }
    /// Copies bytes to a place that is not one of them.
    /// SAFETY: both must have room for that many.
    #[inline(always)]
    pub unsafe fn copy(from: *const u8, to: *mut u8, count: usize) {
        /// Both ends, which overlap.
        /// SAFETY: there must be at least as many bytes as `T` has, and at most twice.
        #[inline(always)]
        unsafe fn ends<T>(from: *const u8, to: *mut u8, count: usize) {
            // SAFETY: as promised.
            unsafe {
                let last = count - size_of::<T>();
                let (a, b) = (read::<T>(from, 0), read::<T>(from, last));
                to.cast::<T>().write_unaligned(a);
                to.add(last).cast::<T>().write_unaligned(b)
            }
        }
        // SAFETY: as promised.
        unsafe {
            match count {
                0 => {}
                1 => *to = *from,
                2..4 => ends::<u16>(from, to, count),
                4..8 => ends::<u32>(from, to, count),
                8..16 => ends::<u64>(from, to, count),
                16..=32 => ends::<u128>(from, to, count),
                _ => std::ptr::copy_nonoverlapping(from, to, count),
            }
        }
    }
}
/// Where characters are in long text with more than ASCII.
struct Marks {
    count: usize,
    /// The place of every character whose number divides by `STEP`.
    places: Vec<usize>,
}
#[allow(dead_code)]
impl Str {
    const HEAD: usize = std::mem::size_of::<Head>();
    const STEP: usize = 32;
    /// Empty text with room for this many bytes.
    fn with_room(room: usize) -> Self {
        // Allocators round up to 16 anyway.
        let size = room
            .checked_add(Self::HEAD + 15)
            .filter(|x| *x <= isize::MAX as usize)
            .expect("text too long")
            & !15;
        let layout = Self::layout(size);
        // SAFETY: the size is not zero, and the head is written before anyone can see it.
        unsafe {
            let at = std::alloc::GlobalAlloc::alloc(&MEMORY, layout).cast::<Head>();
            let Some(at) = std::ptr::NonNull::new(at) else {
                std::alloc::handle_alloc_error(layout)
            };
            at.write(Head {
                owners: 1.into(),
                len: 0,
                room: size - Self::HEAD,
                count: 0.into(),
            });
            Self(at)
        }
    }
    fn layout(size: usize) -> std::alloc::Layout {
        std::alloc::Layout::from_size_align(size, 16).expect("text too long")
    }
    fn of(parts: &[&str]) -> Self {
        let size = parts.iter().map(|s| s.len()).sum();
        note_copy(size);
        let mut new = Self::with_room(size);
        for s in parts {
            // SAFETY: nobody else has it, and there is room for all parts.
            unsafe { new.add(s) }
        }
        new
    }
    /// Many texts, one after another, which have this length together.
    fn gather<'a>(size: usize, parts: impl Iterator<Item = &'a str>) -> Self {
        let mut new = Self::with_room(size);
        let (to, mut len) = (new.bytes_at(), 0);
        for s in parts {
            assert!(s.len() <= size - len, "a text got longer");
            // SAFETY: nobody else has it, and there is room for this part.
            unsafe { short::copy(s.as_ptr(), to.add(len), s.len()) }
            len += s.len()
        }
        // SAFETY: as before. All these bytes have a value now.
        unsafe { new.0.as_mut().len = len }
        new
    }
    /// The text of an ordinary file, read right into its place. Gives nothing if anything
    /// is wrong.
    fn of_file(path: &str) -> Option<Self> {
        use std::io::{ErrorKind::Interrupted, Read};
        let about = std::fs::metadata(path).ok().filter(|x| x.is_file())?;
        let size = usize::try_from(about.len()).ok()?;
        let mut file = std::fs::File::open(path).ok()?;
        // One more byte shows whether the file ends there.
        let mut new = Self::with_room(size.checked_add(1)?);
        // SAFETY: nobody else has it. There is that much room, and it gets a value first.
        let room = unsafe {
            new.bytes_at().write_bytes(0, size + 1);
            std::slice::from_raw_parts_mut(new.bytes_at(), size + 1)
        };
        let mut len = 0;
        while len <= size {
            match file.read(&mut room[len..]) {
                Ok(0) => break,
                Ok(n) => len += n,
                Err(e) if e.kind() == Interrupted => (),
                Err(_) => return None,
            }
        }
        if len > size || std::str::from_utf8(&room[..len]).is_err() {
            return None;
        }
        // SAFETY: as before. These bytes are UTF-8.
        unsafe { new.0.as_mut().len = len }
        Some(new)
    }
    fn head(&self) -> &Head {
        // SAFETY: the block lives as long as its owners.
        unsafe { self.0.as_ref() }
    }
    fn bytes_at(&self) -> *mut u8 {
        // SAFETY: the bytes follow the head in the same block.
        unsafe { self.0.as_ptr().cast::<u8>().add(Self::HEAD) }
    }
    /// Copies bytes to the end, and leaves the number of characters alone.
    /// SAFETY: this must be the only owner, with room for the text.
    unsafe fn add(&mut self, s: &str) {
        // SAFETY: as promised. `s` cannot be in the free room.
        unsafe {
            let len = self.head().len;
            short::copy(s.as_ptr(), self.bytes_at().add(len), s.len());
            self.0.as_mut().len = len + s.len()
        }
    }
    fn as_str(&self) -> &str {
        // SAFETY: only whole texts are put there, one after another.
        unsafe {
            let bytes = std::slice::from_raw_parts(self.bytes_at(), self.head().len);
            std::str::from_utf8_unchecked(bytes)
        }
    }
    fn push_str(&mut self, s: &str) {
        let (len, room) = (self.head().len, self.head().room);
        let more = len.checked_add(s.len()).expect("text too long");
        if self.head().owners.get() == 1 && more <= room {
            // SAFETY: just checked.
            unsafe { self.add(s) }
            self.counted(s);
            return;
        }
        // Twice as much, so that adding again and again copies little.
        let mut new = Self::with_room(more.max(2 * len));
        // SAFETY: it is new, and has room for both.
        unsafe {
            new.add(self);
            new.add(s)
        }
        let count = match self.head().count.get() {
            0 => 0,
            _ => 2 * self.count() + 1,
        };
        new.head().count.set(count);
        new.counted(s);
        *self = new
    }
    /// Keeps the number of characters right after adding text.
    fn counted(&mut self, s: &str) {
        let known = self.head().count.get();
        if known != 0 {
            let count = 2 * (self.forget() + s.chars().count()) + 1;
            self.head().count.set(count)
        }
    }
    /// Frees what is remembered about characters. Gives their number if it is known.
    fn forget(&mut self) -> usize {
        let count = self.head().count.replace(0);
        if count != 0 && count.is_multiple_of(2) {
            // SAFETY: `marks` made it from a Box, and it is not there any more.
            let marks = unsafe { Box::from_raw(count as *mut Marks) };
            return marks.count;
        }
        count / 2
    }
    /// The number of characters.
    #[inline]
    fn count(&self) -> usize {
        match self.head().count.get() {
            0 => {
                let count = self.as_str().chars().count();
                self.head().count.set(2 * count + 1);
                count
            }
            x if x % 2 == 1 => x / 2,
            // SAFETY: `place` put it there, and it stays until the text changes, which
            // needs the only owner.
            x => unsafe { (*(x as *const Marks)).count },
        }
    }
    /// Where a character starts. The number after the last one gives the end.
    fn place(&self, i: usize) -> usize {
        let (s, count) = (self.as_str(), self.count());
        debug_assert!(i <= count);
        if count == s.len() {
            return i;
        }
        let (from, more) = if count <= Self::STEP {
            (0, i)
        } else {
            let known = self.head().count.get();
            if known % 2 == 1 {
                let places = s.char_indices().step_by(Self::STEP).map(|(at, _)| at);
                let places = places.chain((count % Self::STEP == 0).then_some(s.len()));
                let marks = Box::new(Marks {
                    count,
                    places: places.collect(),
                });
                self.head().count.set(Box::into_raw(marks) as usize)
            }
            // SAFETY: as in `count`.
            let marks = unsafe { &*(self.head().count.get() as *const Marks) };
            (marks.places[i / Self::STEP], i % Self::STEP)
        };
        let mut rest = s[from..].chars();
        for _ in 0..more {
            rest.next();
        }
        s.len() - rest.as_str().len()
    }
    /// A character as text of its own.
    fn letter(&self, i: usize) -> Option<Self> {
        if i >= self.count() {
            return None;
        }
        let at = self.place(i);
        let rest = &self.as_str()[at..];
        let c = rest.chars().next()?;
        if c.is_ascii() {
            return Some(ascii(c as u8));
        }
        Some(Self::from(&rest[..c.len_utf8()]))
    }
    /// The digits of a number.
    fn number(x: i64) -> Self {
        const SHORT: usize = 16;
        let digits = Digits::new(x);
        let mut new = Self::with_room(digits.len().max(SHORT));
        // SAFETY: nobody else has it, and there is room for at least that many bytes. Those
        // after the digits mean nothing.
        unsafe {
            if digits.len() <= SHORT {
                new.bytes_at().cast::<[u8; SHORT]>().write(digits.start());
                new.0.as_mut().len = digits.len()
            } else {
                new.add(digits.as_str())
            }
        }
        new.head().count.set(2 * digits.len() + 1);
        new
    }
    /// Adds the digits of a number.
    fn push_int(&mut self, x: i64) {
        let digits = Digits::new(x);
        let (len, room) = (self.head().len, self.head().room);
        let known = self.head().count.get();
        let plain = known == 0 || known % 2 == 1;
        if self.head().owners.get() == 1 && len + Digits::MOST <= room && plain {
            // SAFETY: just checked. All bytes are copied at once, also those after the digits.
            unsafe {
                let to = self.bytes_at().add(len).cast::<[u8; Digits::MOST]>();
                to.write(digits.start());
                self.0.as_mut().len = len + digits.len()
            }
            if known != 0 {
                self.head().count.set(known + 2 * digits.len())
            }
        } else {
            self.push_str(digits.as_str())
        }
    }
    /// The printed form.
    fn show(x: &impl std::fmt::Display) -> Self {
        let mut new = Self::with_room(16);
        let done = std::fmt::Write::write_fmt(&mut new, format_args!("{x}"));
        done.expect("writing to text cannot fail");
        new
    }
    /// The characters from one number up to another. Both must be in the text.
    fn part(&self, from: usize, to: usize) -> Self {
        let (a, b) = (self.place(from), self.place(to));
        if b - a == self.len() {
            return self.clone();
        }
        let new = Self::from(&self.as_str()[a..b]);
        new.head().count.set(2 * (to - from) + 1);
        new
    }
    fn is_ascii(&self) -> bool {
        self.count() == self.len()
    }
    /// Whether nobody else has it.
    fn is_alone(&self) -> bool {
        self.head().owners.get() == 1
    }
    /// With other bytes, all of which are ASCII too.
    fn changed(&self, f: impl Fn(u8) -> u8) -> Self {
        debug_assert!(self.is_ascii());
        let mut new = Self::with_room(self.len());
        // SAFETY: nobody else has it, and there is room for all.
        unsafe {
            for (i, c) in self.bytes().enumerate() {
                new.bytes_at().add(i).write(f(c))
            }
            new.0.as_mut().len = self.len()
        }
        new.head().count.set(2 * self.len() + 1);
        new
    }
    fn upper(&self) -> Self {
        if self.is_ascii() {
            return self.changed(|c| c.to_ascii_uppercase());
        }
        self.to_uppercase().into()
    }
    fn lower(&self) -> Self {
        if self.is_ascii() {
            return self.changed(|c| c.to_ascii_lowercase());
        }
        self.to_lowercase().into()
    }
    #[cold]
    #[inline(never)]
    fn free(&mut self) {
        self.forget();
        let layout = Self::layout(Self::HEAD + self.head().room);
        // SAFETY: this was the last owner, and the size is that of `with_room`.
        unsafe { std::alloc::GlobalAlloc::dealloc(&MEMORY, self.0.as_ptr().cast(), layout) }
    }
}
/// Pairs of digits, because dividing is the slow part of finding them.
const PAIRS: [[u8; 2]; 100] = {
    let mut all = [[0; 2]; 100];
    let mut i = 0;
    while i < 100 {
        all[i] = [b'0' + i as u8 / 10, b'0' + i as u8 % 10];
        i += 1
    }
    all
};
/// The digits of a number, at the end of the first 20 bytes.
struct Digits {
    all: [u8; 40],
    at: usize,
}
impl Digits {
    /// As many as the longest number has.
    const MOST: usize = 20;
    #[inline(always)]
    fn new(x: i64) -> Self {
        let (mut all, mut at) = ([0; 40], Self::MOST);
        let mut rest = x.unsigned_abs();
        while rest >= 10 {
            at -= 2;
            all[at..at + 2].copy_from_slice(&PAIRS[(rest % 100) as usize]);
            rest /= 100
        }
        if rest > 0 || at == Self::MOST {
            at -= 1;
            all[at] = b'0' + rest as u8
        }
        if x < 0 {
            at -= 1;
            all[at] = b'-'
        }
        Self { all, at }
    }
    fn len(&self) -> usize {
        Self::MOST - self.at
    }
    fn as_str(&self) -> &str {
        // SAFETY: only ASCII was put there.
        unsafe { std::str::from_utf8_unchecked(&self.all[self.at..Self::MOST]) }
    }
    /// The first bytes, some of which are no digits.
    #[inline(always)]
    fn start<const N: usize>(&self) -> [u8; N] {
        const { assert!(N <= Self::MOST) };
        // SAFETY: there are twice as many.
        unsafe { self.all.as_ptr().add(self.at).cast::<[u8; N]>().read() }
    }
}
/// A decimal number of a usual size with no more than 15 digits, as Rust prints it. Different
/// texts of this kind are different numbers, so a number has only one, and none is shorter.
struct Decimal {
    all: [u8; Self::ROOM],
    at: usize,
}
impl Decimal {
    /// For a sign, the 20 digits of the largest whole number, the point and `0`.
    const ROOM: usize = 24;
    /// Gives nothing for all other numbers. `point` asks for one also in whole numbers.
    #[inline]
    fn new(x: f64, point: bool) -> Option<Self> {
        const DIGITS: usize = 15;
        const TENS: [f64; DIGITS + 1] = [
            1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
        ];
        let size = x.abs();
        let (mut n, mut after) = (0, 0);
        if size != 0. {
            if !(1e-4..1e15).contains(&size) {
                return None;
            }
            let whole = size as u64;
            after = DIGITS - whole.checked_ilog10().map_or(0, |x| x as usize + 1);
            // Dividing exact numbers rounds once, as reading the text does.
            n = (size * TENS[after] + 0.5) as u64;
            if n as f64 / TENS[after] != size {
                return None;
            }
            for (zeros, ten) in [(8, 100_000_000), (4, 10_000), (2, 100), (1, 10)] {
                if after >= zeros && n % ten == 0 {
                    n /= ten;
                    after -= zeros
                }
            }
        }
        Some(Self::of(n, after, point, x.is_sign_negative()))
    }
    /// `n` with a point before the last `after` digits, of which there are at most 15.
    #[inline]
    fn of(mut n: u64, after: usize, point: bool, minus: bool) -> Self {
        let (mut all, mut at) = ([0; Self::ROOM], Self::ROOM);
        let mut left = after;
        while left >= 2 {
            at -= 2;
            all[at..at + 2].copy_from_slice(&PAIRS[(n % 100) as usize]);
            n /= 100;
            left -= 2
        }
        if left > 0 {
            at -= 1;
            all[at] = b'0' + (n % 10) as u8;
            n /= 10
        }
        if after == 0 && point {
            at -= 1;
            all[at] = b'0'
        }
        if after > 0 || point {
            at -= 1;
            all[at] = b'.'
        }
        while n >= 10 {
            at -= 2;
            all[at..at + 2].copy_from_slice(&PAIRS[(n % 100) as usize]);
            n /= 100
        }
        if n > 0 || matches!(all.get(at), None | Some(b'.')) {
            at -= 1;
            all[at] = b'0' + n as u8
        }
        if minus {
            at -= 1;
            all[at] = b'-'
        }
        Self { all, at }
    }
    /// `x` rounded to so many digits after the point, at most 15, a half away from zero. The
    /// digits are those of the exact value. Gives nothing for numbers that are too large.
    #[inline]
    fn rounded(x: f64, digits: usize) -> Option<Self> {
        const TENS: [u64; 16] = {
            let (mut all, mut i) = ([1; 16], 1);
            while i < 16 {
                all[i] = all[i - 1] * 10;
                i += 1
            }
            all
        };
        const WHOLE: u32 = f64::MANTISSA_DIGITS - 1;
        // Numbers below 2^53 have no more bits before the point than there are in the fraction,
        // and the smallest ones, which have fewer bits, are all rounded to zero.
        let size = x.abs();
        if size >= (1u64 << f64::MANTISSA_DIGITS) as f64 {
            return None;
        }
        let bits = size.to_bits();
        let fraction = bits & ((1 << WHOLE) - 1) | 1 << WHOLE;
        // The value is `fraction` / 2^`down`, with `down` from 0 on.
        let down = 1023 + WHOLE - (bits >> WHOLE) as u32;
        let n = if down > 126 {
            0
        } else {
            // Below 2^103, so that adding a half fits.
            let all = u128::from(fraction) * u128::from(TENS[digits]);
            u64::try_from((all + ((1 << down) >> 1)) >> down).ok()?
        };
        Some(Self::of(n, digits, false, x < 0. && n > 0))
    }
    fn as_str(&self) -> &str {
        // SAFETY: only ASCII was put there.
        unsafe { std::str::from_utf8_unchecked(&self.all[self.at..]) }
    }
}
/// One character of ASCII. All uses share the same one.
fn ascii(c: u8) -> Str {
    thread_local! {
        static ALL: [Str; 128] = std::array::from_fn(|c| {
            Str::from((c as u8 as char).encode_utf8(&mut [0]) as &str)
        });
    }
    ALL.with(|all| all[usize::from(c)].clone())
}
thread_local! {
    static COPIED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
/// What copies of large values have cost this thread so far, in nodes of a program that the
/// interpreter runs in the same time. See `hot::Copies`.
fn copied() -> u64 {
    COPIED.get()
}
#[inline(always)]
fn note_copy(bytes: usize) {
    const NODE: usize = 512;
    if bytes >= NODE {
        COPIED.set(COPIED.get() + (bytes / NODE) as u64)
    }
}
impl Clone for Str {
    #[inline]
    fn clone(&self) -> Self {
        let owners = &self.head().owners;
        // Each owner takes 8 bytes, so the number cannot get past the largest one.
        owners.set(owners.get() + 1);
        Self(self.0)
    }
}
impl Drop for Str {
    #[inline]
    fn drop(&mut self) {
        let owners = &self.head().owners;
        owners.set(owners.get() - 1);
        if owners.get() == 0 {
            self.free()
        }
    }
}
impl std::ops::Deref for Str {
    type Target = str;
    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}
impl AsRef<str> for Str {
    fn as_ref(&self) -> &str {
        self
    }
}
impl std::borrow::Borrow<str> for Str {
    fn borrow(&self) -> &str {
        self
    }
}
impl From<&str> for Str {
    fn from(s: &str) -> Self {
        Self::of(&[s])
    }
}
impl From<String> for Str {
    fn from(s: String) -> Self {
        Self::from(s.as_str())
    }
}
impl PartialEq for Str {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0 || short::same(self.as_bytes(), other.as_bytes())
    }
}
impl Eq for Str {}
impl std::hash::Hash for Str {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (**self).hash(state)
    }
}
impl std::fmt::Write for Str {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.push_str(s);
        Ok(())
    }
}
impl std::fmt::Display for Str {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&**self, f)
    }
}
impl std::fmt::Debug for Str {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&**self, f)
    }
}
#[cfg(test)]
mod letters_tests {
    use super::*;
    use std::fmt::Write;
    #[test]
    fn short_texts_by_words() {
        let all: String = (0..100)
            .map(|i| char::from(b'!' + (i * 7 % 90) as u8))
            .collect();
        for (count, from) in (0..70).flat_map(|n| (0..9).map(move |i| (n, i))) {
            let s = &all[from..from + count];
            let same = s.to_string();
            assert!(
                short::same(s.as_bytes(), same.as_bytes())
                    && short::hash(s, 5) == short::hash(&same, 5)
            );
            assert!(!short::same(
                s.as_bytes(),
                &all.as_bytes()[from..=from + count]
            ));
            for i in 0..count {
                let mut other = same.clone().into_bytes();
                other[i] ^= 1;
                let other = String::from_utf8(other).unwrap();
                assert!(!short::same(s.as_bytes(), other.as_bytes()), "{s} {other}");
                assert!(short::hash(s, 5) != short::hash(&other, 5));
            }
            let mut to = [7; 90];
            // SAFETY: there is room for all of them.
            unsafe { short::copy(s.as_ptr(), to.as_mut_ptr().add(3), count) }
            assert_eq!(to[3..3 + count], *s.as_bytes());
            assert!(to[..3].iter().chain(&to[3 + count..]).all(|x| *x == 7));
        }
    }
    #[test]
    fn all_places_and_the_next_special_byte() {
        let mut seed = 9u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(11);
            (seed >> 33) as usize % n
        };
        for _ in 0..30_000 {
            let some = ["a", "b", "\"", "\\", "\n", "ก", " ", "é", "\x7f", "\x1f"];
            let kinds = 1 + next(some.len());
            let s: String = (0..next(40)).map(|_| some[next(kinds)]).collect();
            for part in ["a", "ab", "aa", "\"", "ก", "b\\"] {
                let mut found = vec![];
                short::places(&s, part, |at| found.push(at));
                let known: Vec<_> = s.match_indices(part).map(|x| x.0).collect();
                assert_eq!(found, known, "{s:?} {part:?}");
            }
            let special = |b| matches!(b, b'"' | b'\\' | 0..b' ');
            let first = s.bytes().position(special).unwrap_or(s.len());
            assert_eq!(short::special(s.as_bytes()), first, "{s:?}");
        }
    }
    #[test]
    fn a_file_right_into_its_place() {
        let path = std::env::temp_dir().join(format!("tai-letters-{}", std::process::id()));
        let read = |bytes: &[u8]| {
            std::fs::write(&path, bytes).unwrap();
            Str::of_file(path.to_str().unwrap())
        };
        for text in ["", "a", "ไทย", &"0123456789".repeat(20_000)] {
            assert_eq!(read(text.as_bytes()).unwrap().as_str(), text);
        }
        assert!(read(b"\xff").is_none() && Str::of_file("/").is_none());
        std::fs::remove_file(&path).unwrap();
        assert!(Str::of_file(path.to_str().unwrap()).is_none());
    }
    #[test]
    fn a_part_is_found_where_it_starts() {
        let mut seed = 5u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(11);
            (seed >> 33) as usize % n
        };
        // Few letters, so that many places look right.
        let letters = ["a", "b", "ก", "ข", "a"];
        for round in 0..20_000 {
            let kinds = 1 + round % letters.len();
            let text: String = (0..next(80)).map(|_| letters[next(kinds)]).collect();
            let part: String = (0..1 + next(5)).map(|_| letters[next(kinds)]).collect();
            assert_eq!(short::find(&text, &part), text.find(&part), "{text} {part}");
        }
        for part in ["ab", "ba", "aba", "กa", "aก", "b"] {
            let text = format!("{}{part}", "กaaกกaกaaa".repeat(40));
            assert_eq!(short::find(&text, part), text.find(part));
            assert_eq!(short::find(&text, &text), Some(0));
            assert_eq!(short::find(part, &text), None);
        }
    }
    // Every operation beside the same one on an ordinary String.
    #[test]
    fn like_an_ordinary_text() {
        let words = [
            "",
            "a",
            "ab c",
            "ไทย",
            "กำลังทำ",
            "é",
            "🙂",
            "\n",
            "0123456789",
        ];
        let mut seed = 11u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as usize % n
        };
        for only_ascii in [false, true] {
            for _ in 0..200 {
                let (mut ours, mut theirs) = (Str::from(""), String::new());
                let mut kept: Vec<(Str, String)> = vec![];
                for _ in 0..60 {
                    let word = words[next(words.len())];
                    if only_ascii && !word.is_ascii() {
                        continue;
                    }
                    match next(9) {
                        8 => {
                            let x = (next(1 << 40) as i64) >> next(41);
                            let x = if next(2) == 0 { x } else { -x };
                            ours.push_int(x);
                            theirs += &x.to_string()
                        }
                        0..=3 => {
                            ours.push_str(word);
                            theirs.push_str(word)
                        }
                        4 => {
                            write!(ours, "{word}{}", 7).unwrap();
                            write!(theirs, "{word}{}", 7).unwrap()
                        }
                        // A copy keeps its text when the other one goes on.
                        5 => kept.push((ours.clone(), theirs.clone())),
                        6 => assert_eq!(ours.count(), theirs.chars().count()),
                        _ => {
                            let count = theirs.chars().count();
                            let i = next(count + 1);
                            let letter = theirs.chars().nth(i).map(String::from);
                            assert_eq!(ours.letter(i).as_deref(), letter.as_deref());
                            let j = i + next(count - i + 1);
                            let part: String = theirs.chars().skip(i).take(j - i).collect();
                            let ours = ours.part(i, j);
                            assert_eq!(*ours, *part);
                            assert_eq!(ours.count(), j - i)
                        }
                    }
                    assert_eq!(*ours, *theirs);
                }
                assert_eq!(ours.is_ascii(), theirs.is_ascii());
                kept.push((ours, theirs));
                for (ours, theirs) in &kept {
                    assert_eq!(**ours, **theirs);
                    let count = theirs.chars().count();
                    assert_eq!(ours.count(), count);
                    for i in 0..=count {
                        let place = theirs.char_indices().nth(i).map_or(theirs.len(), |x| x.0);
                        assert_eq!(ours.place(i), place);
                    }
                }
            }
        }
    }
    #[test]
    fn numbers_as_text() {
        let mut x = 1i64;
        for _ in 0..63 {
            for y in [x, x - 1, x + 1, -x, 1 - x, x / 3, x / 10 * 10] {
                let ours = Str::number(y);
                assert_eq!(*ours, *y.to_string());
                assert_eq!(ours.count(), y.to_string().len());
                assert_eq!(Str::show(&y), ours);
            }
            x = x.wrapping_mul(2).max(1)
        }
        for y in [0, 9, 10, 99, 100, 101, 1000, i64::MAX, i64::MIN, -9, -10] {
            assert_eq!(*Str::number(y), *y.to_string());
        }
    }
    // As Rust prints them, which finds the shortest text in another way.
    #[test]
    fn decimals_as_text() {
        let mut seed = 4u64;
        let mut next = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            seed >> 20
        };
        let mut quick = 0;
        let mut check = |x: f64| {
            for x in [x, -x] {
                if let Some(ours) = Decimal::new(x, false) {
                    assert_eq!(ours.as_str(), format!("{x}"));
                    assert_eq!(Decimal::new(x, true).unwrap().as_str(), format!("{x:?}"));
                    quick += 1
                }
            }
        };
        for x in [
            0.,
            1.,
            10.,
            0.1,
            0.5,
            1e-4,
            1e15,
            999_999_999_999_999.,
            0.000_123_4,
        ] {
            check(x);
            check(f64::from_bits(x.to_bits() + 1));
            check(f64::from_bits(x.to_bits().saturating_sub(1)))
        }
        for x in [
            f64::NAN,
            f64::INFINITY,
            f64::MIN_POSITIVE,
            f64::MAX,
            1e300,
            1e-5,
        ] {
            assert!(Decimal::new(x, false).is_none(), "{x}")
        }
        for i in 0..300_000 {
            // Up to 17 digits and any number of them after the point.
            let digits = next() % 10u64.pow(1 + i % 17);
            let x: f64 = format!("{digits}e-{}", next() % 20).parse().unwrap();
            check(x);
            check(f64::from_bits(x.to_bits() + next() % 3));
            check(f64::from_bits(next() << 20 | next()))
        }
        assert!(quick > 400_000, "{quick}")
    }
    #[test]
    fn owners_are_counted() {
        let a = Str::from("text");
        let b = a.clone();
        assert!(a == b && a.head().owners.get() == 2);
        assert!(a == Str::from("text") && a != Str::from("Text"));
        drop(a);
        assert_eq!(b.head().owners.get(), 1);
        let c = Str::from("xay").letter(1).unwrap();
        assert!(c.head().owners.get() >= 2, "one text for all letters a");
        assert_eq!(Str::of(&["a", "", "ข", "c"]), Str::from("aขc"));
        assert_eq!(Str::from(String::new()).letter(0), None);
        assert_eq!(format!("{c} {c:?}"), "a \"a\"");
    }
}
