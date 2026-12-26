// Tables for the names in a program. The ones of the standard library also hold against keys
// that somebody chose to make them slow, which costs a large part of the time of `tai check`.
// Data that a program reads, such as the keys of a Dict, must not go into these.
use std::hash::{BuildHasherDefault, Hasher};

pub type HashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<Quick>>;
pub type HashSet<K> = std::collections::HashSet<K, BuildHasherDefault<Quick>>;

#[derive(Default, Clone, Copy)]
pub struct Quick(u64);
impl Quick {
    fn add(&mut self, x: u64) {
        // The upper half of the product has all bits of both, and the table uses the lower one.
        let all = u128::from(self.0 ^ x) * 0x9e37_79b9_7f4a_7c15;
        self.0 = (all as u64) ^ ((all >> 64) as u64)
    }
}
impl Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        let (parts, rest) = bytes.as_chunks::<8>();
        for x in parts {
            self.add(u64::from_le_bytes(*x))
        }
        let mut last = [0; 8];
        last[..rest.len()].copy_from_slice(rest);
        self.add(u64::from_le_bytes(last) ^ bytes.len() as u64)
    }
    // The end of a text, whose length is in already.
    fn write_u8(&mut self, x: u8) {
        self.0 = self.0.rotate_left(5) ^ u64::from(x)
    }
    fn write_usize(&mut self, x: usize) {
        self.add(x as u64)
    }
    fn finish(&self) -> u64 {
        self.0
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::Hash;

    /// Names like those of programs must not share their places in a table.
    #[test]
    fn names_that_look_alike_are_apart() {
        let mut all = std::collections::HashSet::new();
        let (mut places, mut tops) = (vec![0; 1 << 12], vec![0; 128]);
        let words = ["", "x", "item", "ผลรวม", "a_rather_long_name_"];
        for i in 0..4000 {
            for word in words {
                let mut h = Quick::default();
                format!("{word}{i}").hash(&mut h);
                let h = h.finish();
                all.insert(h);
                places[h as usize & 0xfff] += 1;
                tops[(h >> 57) as usize] += 1
            }
        }
        assert_eq!(all.len(), 20_000);
        // 5 in each place on average, and 156 for the upper bits.
        assert!(places.iter().all(|n| *n < 25), "{:?}", places.iter().max());
        assert!(tops.iter().all(|n| (80..260).contains(n)), "{tops:?}")
    }
}
