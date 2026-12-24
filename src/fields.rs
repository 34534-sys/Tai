// The named values of a Dict or struct. Most hold a few names, which a short list in the
// order of the names holds best. More are found by their hash. Whoever goes through them
// sees the order of the names either way.
// Names are shared: every struct of a type uses the same ones.
type Named = (Rc<str>, Value);
#[derive(Clone)]
#[repr(C, u8)]
enum Fields {
    Few(Vec<Named>),
    Many(Box<Table>),
}
/// Names in the order they came, with the places where their hashes lead.
#[derive(Clone)]
struct Table {
    items: Vec<Named>,
    /// The hash above the position of the item, which counts from 1. Zero is a free place.
    /// Their number is a power of two, and at least a quarter of them is free.
    places: Vec<u64>,
    /// Differs in every run, so that nobody can prepare names that all lead to one place.
    seed: u64,
}
impl Table {
    /// From names that are all different.
    fn new(items: Vec<Named>) -> Self {
        use std::hash::{BuildHasher, Hasher, RandomState};
        thread_local! {
            static SEED: u64 = RandomState::new().build_hasher().finish() | 1;
        }
        let mut new = Self {
            places: vec![],
            seed: SEED.with(|x| *x),
            items,
        };
        new.spread((2 * new.items.len()).next_power_of_two());
        new
    }
    fn hash(&self, name: &str) -> u64 {
        fn mix(a: u64, b: u64) -> u64 {
            let x = u128::from(a) * u128::from(b);
            x as u64 ^ (x >> 64) as u64
        }
        let (words, rest) = name.as_bytes().as_chunks::<8>();
        let mut h = self.seed ^ (name.len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        for w in words {
            h = mix(h ^ u64::from_le_bytes(*w), 0xa076_1d64_78bd_642f)
        }
        let mut last = [0; 8];
        last[..rest.len()].copy_from_slice(rest);
        mix(h ^ u64::from_le_bytes(last), 0xe703_7ed1_a0b4_28db) >> 32
    }
    /// The item of a name, or the free place where it belongs.
    fn find(&self, name: &str, hash: u64) -> Result<usize, usize> {
        let last = self.places.len() - 1;
        let mut at = hash as usize & last;
        loop {
            let place = self.places[at];
            if place == 0 {
                return Err(at);
            }
            let item = (place as u32 - 1) as usize;
            if place >> 32 == hash && *self.items[item].0 == *name {
                return Ok(item);
            }
            at = (at + 1) & last
        }
    }
    fn position(&self, name: &str) -> Option<usize> {
        self.find(name, self.hash(name)).ok()
    }
    /// Makes this many places.
    fn spread(&mut self, count: usize) {
        self.places = vec![0; count];
        for (i, (name, _)) in self.items.iter().enumerate() {
            let hash = self.hash(name);
            let mut at = hash as usize & (count - 1);
            while self.places[at] != 0 {
                at = (at + 1) & (count - 1)
            }
            self.places[at] = hash << 32 | (i as u64 + 1)
        }
    }
    /// Changes the value of a name, or adds the name.
    fn put(&mut self, name: &str, x: Value, new: impl FnOnce() -> Rc<str>) -> Option<Value> {
        let hash = self.hash(name);
        let at = match self.find(name, hash) {
            Ok(item) => return Some(std::mem::replace(&mut self.items[item].1, x)),
            Err(at) => at,
        };
        let count = self.items.len() + 1;
        assert!(count < u32::MAX as usize, "too many names in a Dict");
        self.items.push((new(), x));
        if 4 * count > 3 * self.places.len() {
            self.spread(2 * self.places.len())
        } else {
            self.places[at] = hash << 32 | count as u64
        }
        None
    }
    fn in_order(&self) -> Vec<&Named> {
        let mut all: Vec<_> = self.items.iter().collect();
        all.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        all
    }
}
impl Fields {
    const FEW: usize = 16;
    fn new() -> Self {
        Self::Few(vec![])
    }
    fn with_room(n: usize) -> Self {
        Self::Few(Vec::with_capacity(n.min(Self::FEW)))
    }
    /// From names that are all different and in order.
    fn sorted(v: Vec<Named>) -> Self {
        if v.len() > Self::FEW {
            return Self::Many(Box::new(Table::new(v)));
        }
        Self::Few(v)
    }
    fn len(&self) -> usize {
        match self {
            Self::Few(v) => v.len(),
            Self::Many(t) => t.items.len(),
        }
    }
    fn get(&self, key: &str) -> Option<&Value> {
        match self {
            // Names of the program are shared, so the address is mostly enough.
            Self::Few(v) => v
                .iter()
                .find(|(k, _)| std::ptr::addr_eq(k.as_ptr(), key.as_ptr()))
                .or_else(|| v.iter().find(|(k, _)| **k == *key))
                .map(|(_, x)| x),
            Self::Many(t) => t.position(key).map(|i| &t.items[i].1),
        }
    }
    fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    /// Gives back the value that the name had.
    fn insert(&mut self, key: Rc<str>, x: Value) -> Option<Value> {
        self.put(&key.clone(), x, || key)
    }
    /// Changes the value of a name, or adds the name, which `new` makes only then.
    fn put(&mut self, key: &str, x: Value, new: impl FnOnce() -> Rc<str>) -> Option<Value> {
        let v = match self {
            Self::Many(t) => return t.put(key, x, new),
            Self::Few(v) => v,
        };
        match v.binary_search_by(|(k, _)| (**k).cmp(key)) {
            Ok(i) => return Some(std::mem::replace(&mut v[i].1, x)),
            Err(_) if v.len() == Self::FEW => {
                let mut all = std::mem::take(v);
                all.push((new(), x));
                *self = Self::Many(Box::new(Table::new(all)))
            }
            Err(i) => {
                if v.len() == v.capacity() {
                    v.reserve_exact(v.len().max(1))
                }
                v.insert(i, (new(), x))
            }
        }
        None
    }
    /// In the order of the names.
    fn iter(&self) -> impl Iterator<Item = (&Rc<str>, &Value)> {
        let (few, many) = match self {
            Self::Few(v) => (&v[..], vec![]),
            Self::Many(t) => (&[][..], t.in_order()),
        };
        few.iter().chain(many).map(|(k, x)| (k, x))
    }
    /// In no order that means anything.
    fn unordered(&self) -> &[Named] {
        match self {
            Self::Few(v) => v,
            Self::Many(t) => &t.items,
        }
    }
}
impl FromIterator<Named> for Fields {
    fn from_iter<I: IntoIterator<Item = Named>>(items: I) -> Self {
        let mut all = Self::new();
        for (k, x) in items {
            all.insert(k, x);
        }
        all
    }
}
impl PartialEq for Fields {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .unordered()
                .iter()
                .all(|(k, x)| other.get(k).is_some_and(|y| x == y))
    }
}
impl<const N: usize> From<[Named; N]> for Fields {
    fn from(items: [Named; N]) -> Self {
        let mut all = Self::with_room(N);
        for (k, x) in items {
            all.insert(k, x);
        }
        all
    }
}
#[cfg(test)]
mod fields_tests {
    use super::*;
    // Grows past the limit between the two forms, with names put again on the way.
    #[test]
    fn like_an_ordinary_map() {
        let mut seed = 7u64;
        for most in [1, 2, 5, Fields::FEW, Fields::FEW + 1, 40, 900] {
            let mut ours = Fields::new();
            let mut map = std::collections::BTreeMap::new();
            for i in 0..(3 * most as i64).max(200) {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let n = (seed >> 33) as usize % most;
                // Names of every length, some of them equal in all but the last byte.
                let key = format!("ชื่อ{}{n}", "x".repeat(n % 21));
                assert_eq!(ours.get(&key), map.get(&key));
                assert_eq!(ours.contains_key(&key), map.contains_key(&key));
                let copy = ours.clone();
                let old = ours.insert(key.as_str().into(), Value::Int(i));
                assert_eq!(old, map.insert(key.clone(), Value::Int(i)));
                assert!(copy != ours, "a copy must not change");
                let new = || unreachable!("the name is there");
                assert_eq!(ours.put(&key, Value::Int(-i), new), Some(Value::Int(i)));
                map.insert(key, Value::Int(-i));
                assert_eq!(ours.len(), map.len());
                assert!(
                    ours.iter()
                        .map(|(k, x)| (k.as_ref(), x))
                        .eq(map.iter().map(|(k, x)| (k.as_str(), x)))
                );
            }
            assert_eq!(matches!(ours, Fields::Few(_)), map.len() <= Fields::FEW);
            // The order in which names came does not matter.
            let all = map.iter().map(|(k, x)| (Rc::from(k.as_str()), x.clone()));
            let same = Fields::from_iter(all.clone().rev());
            assert!(same == ours && Fields::sorted(all.collect()) == ours);
            let other = map.keys().map(|k| (Rc::from(k.as_str()), Value::Unit));
            assert!(Fields::from_iter(other) != ours);
        }
    }
    #[test]
    fn takes_no_more_room_than_needed() {
        let named = |n| Fields::from_iter((0..n).map(|i| (i.to_string().into(), Value::Int(i))));
        for (n, room) in [(0, 0), (1, 1), (2, 2), (3, 4), (9, 16), (16, 16)] {
            let Fields::Few(v) = named(n) else {
                panic!("{n}")
            };
            assert_eq!(v.capacity(), room);
        }
        assert!(std::mem::size_of::<Value>() <= 16 && std::mem::size_of::<Named>() <= 32);
    }
}
