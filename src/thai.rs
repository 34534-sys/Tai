// The order of words in a Thai dictionary, as `sort(names, order = "thai")` uses it. It agrees
// with the Thai order of the Unicode CLDR for Thai and English letters. Shared by the
// interpreter and native programs.
use super::*;

/// From low to high. What is not in here and is no letter counts for nothing.
const FIRST: &str = "`^+<=>|~$฿0123456789กขฃคฅฆงจฉชซฌญฎฏฐฑฒณดตถทธนบปผฝพฟภมยรฤลฦวศษสหฬอฮํะัาิีึืุูเแโใไฺabcdefghijklmnopqrstuvwxyz";
/// These only matter when all letters are the same.
const SECOND: &str = "๎์็่้๊๋";

/// Two words are in the order of their keys. The parts are the letters, then the tones and other
/// marks, then upper case.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub struct Key(Vec<u32>, Vec<u8>, Vec<u8>);

fn place(all: &str, c: char) -> Option<usize> {
    all.chars().position(|x| x == c)
}
fn is_letter(c: char) -> bool {
    ('ก'..='ฮ').contains(&c)
}
impl Key {
    pub fn new(word: &str) -> Self {
        let mut key = Self(vec![], vec![], vec![]);
        let mut all = word.chars().peekable();
        // A mark on something that counts for nothing does the same.
        let mut counts = true;
        while let Some(c) = all.next() {
            // The vowel in front of a letter is spoken after it.
            if let 'เ'..='ไ' = c
                && let Some(letter) = all.next_if(|x| is_letter(*x))
            {
                key.letter(letter);
                key.letter(c);
                counts = true;
                continue;
            }
            // One vowel of two parts, also when somebody wrote these the other way round.
            let parts = match c {
                'ำ' => Some(3),
                'ํ' => all.next_if_eq(&'า').map(|_| 2),
                _ => None,
            };
            if let Some(way) = parts {
                key.letter('า');
                counts = key.letter('ํ');
                *key.2.last_mut().expect("the vowel") = way
            } else if let Some(at) = place(SECOND, c) {
                // Typed too early, a mark still comes after the vowel below the letter.
                if let Some(below) = all.next_if(|x| ('ุ'..='ฺ').contains(x)) {
                    counts = key.letter(below)
                }
                if counts {
                    key.1.push(at as u8 + 2);
                    key.2.push(1)
                }
            } else {
                counts = key.letter(c)
            }
        }
        key
    }
    fn letter(&mut self, c: char) -> bool {
        let (small, late) = match c {
            'ๅ' => ('า', true),
            '๐'..='๙' => (char::from(b'0' + (c as u32 - '๐' as u32) as u8), false),
            _ => (c.to_lowercase().next().unwrap_or(c), c.is_uppercase()),
        };
        let at = match place(FIRST, small) {
            Some(at) => at as u32,
            None if small.is_alphanumeric() && !matches!(small, 'ๆ' | 'ฯ') => {
                0x1000 + small as u32
            }
            None => return false,
        };
        self.0.push(at);
        self.1.push(1);
        self.2.push(1 + u8::from(late));
        true
    }
}
/// Whether a program asks for this order. No other one has a name.
pub fn wanted(order: &str) -> R<bool> {
    match order {
        "thai" => Ok(true),
        _ => Err(format!("unknown order '{order}', use \"thai\"")),
    }
}
/// Finds all places in the order of their texts. Equal ones stay in their order.
pub fn places<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<(Key, usize)> {
    let mut all: Vec<_> = texts.enumerate().map(|(i, s)| (Key::new(s), i)).collect();
    all.sort();
    all
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The words are in the order that ICU 79 gives them, equal ones on one line.
    #[test]
    fn same_order_as_icu() {
        let lines: Vec<_> = include_str!("../tests/thai_order.txt").lines().collect();
        assert!(lines.len() >= 100);
        let keys = |line: &str| line.split('\t').map(Key::new).collect::<Vec<_>>();
        for pair in lines.windows(2) {
            let (a, b) = (keys(pair[0]), keys(pair[1]));
            assert!(a.iter().all(|x| *x == a[0]), "{}", pair[0]);
            assert!(a[0] < b[0], "{} before {}", pair[0], pair[1]);
        }
    }
}
