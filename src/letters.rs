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
            let at = std::alloc::alloc(layout).cast::<Head>();
            let Some(at) = std::ptr::NonNull::new(at) else {
                std::alloc::handle_alloc_error(layout)
            };
            at.write(Head {
                owners: 1.into(),
                len: 0,
                room: size - Self::HEAD,
                count: 1.into(),
            });
            Self(at)
        }
    }
    fn layout(size: usize) -> std::alloc::Layout {
        std::alloc::Layout::from_size_align(size, 16).expect("text too long")
    }
    fn of(parts: &[&str]) -> Self {
        let mut new = Self::with_room(parts.iter().map(|s| s.len()).sum());
        for s in parts {
            // SAFETY: nobody else has it, and there is room for all parts.
            unsafe { new.add(s) }
        }
        new.head().count.set(0);
        new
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
            std::ptr::copy_nonoverlapping(s.as_ptr(), self.bytes_at().add(len), s.len());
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
        // Pairs of digits, because dividing is the slow part.
        const PAIRS: [[u8; 2]; 100] = {
            let mut all = [[0; 2]; 100];
            let mut i = 0;
            while i < 100 {
                all[i] = [b'0' + i as u8 / 10, b'0' + i as u8 % 10];
                i += 1
            }
            all
        };
        let (mut digits, mut at) = ([0; 20], 20);
        let mut rest = x.unsigned_abs();
        while rest >= 10 {
            at -= 2;
            digits[at..at + 2].copy_from_slice(&PAIRS[(rest % 100) as usize]);
            rest /= 100
        }
        if rest > 0 || at == 20 {
            at -= 1;
            digits[at] = b'0' + rest as u8
        }
        if x < 0 {
            at -= 1;
            digits[at] = b'-'
        }
        // SAFETY: only ASCII was put there.
        let new = Self::from(unsafe { std::str::from_utf8_unchecked(&digits[at..]) });
        new.head().count.set(2 * (20 - at) + 1);
        new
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
    /// Text that is only ASCII, made from its bytes.
    fn is_ascii(&self) -> bool {
        self.count() == self.len()
    }
    #[cold]
    #[inline(never)]
    fn free(&mut self) {
        self.forget();
        let layout = Self::layout(Self::HEAD + self.head().room);
        // SAFETY: this was the last owner, and the size is that of `with_room`.
        unsafe { std::alloc::dealloc(self.0.as_ptr().cast(), layout) }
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
        self.0 == other.0 || **self == **other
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
                    match next(8) {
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
