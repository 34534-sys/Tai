// Errors in the language of the person who reads them. Only what is shown is translated: the
// text that a program gets from `attempt` is the same on every computer.
use super::*;
use std::sync::OnceLock;

/// An English line, then the Thai one. `…` stands for a part that stays as it is, and `…2` for
/// the second one. The first line that fits counts.
fn lines() -> &'static str {
    static LINES: OnceLock<String> = OnceLock::new();
    LINES.get_or_init(|| packed::text(packed!("src/speak.txt")))
}
const HOLE: char = '…';

/// Whether to speak Thai: what `TAI_LANG` says, or else the language of the computer.
fn wanted() -> R<bool> {
    match std::env::var("TAI_LANG").as_deref() {
        Ok("th") => Ok(true),
        Ok("en") => Ok(false),
        Ok(x) => Err(format!(
            "TAI_LANG is '{x}', use th or en, or leave it unset"
        )),
        Err(_) => Ok(of_the_computer()),
    }
}
fn of_the_computer() -> bool {
    let set = |n| std::env::var(n).ok().filter(|x| !x.is_empty());
    let known = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set);
    known.map_or_else(of_the_system, |x| x == "th" || x.starts_with("th_"))
}
#[cfg(not(windows))]
fn of_the_system() -> bool {
    false
}
#[cfg(windows)]
fn of_the_system() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // SAFETY: it takes nothing and only gives a number.
    let id = unsafe { GetUserDefaultUILanguage() };
    // The lower bits are the language without the country.
    id & 0x3ff == 0x1e
}
/// Refuses a setting that means nothing.
pub fn check() -> R<()> {
    wanted().map(|_| ())
}
fn is_thai() -> bool {
    static THAI: OnceLock<bool> = OnceLock::new();
    *THAI.get_or_init(|| wanted().unwrap_or(false))
}
/// An error as it is shown, with `error: ` in front.
pub fn error(e: &str) -> String {
    match is_thai() {
        true => format!("ข้อผิดพลาด: {}", thai(e)),
        false => format!("error: {e}"),
    }
}
/// The text of an error without anything in front.
pub fn message(e: &str) -> String {
    match is_thai() {
        true => thai(e),
        false => e.into(),
    }
}
/// For a page that knows its language.
#[cfg(target_arch = "wasm32")]
pub fn in_thai(e: &str) -> String {
    thai(e)
}
/// The parts of `text` that the holes of `pattern` stand for.
fn parts<'a>(pattern: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut pieces = pattern.split(HOLE);
    let mut rest = text.strip_prefix(pieces.next()?)?;
    let pieces: Vec<_> = pieces.collect();
    let Some((last, middle)) = pieces.split_last() else {
        return rest.is_empty().then(Vec::new);
    };
    let mut out = vec![];
    for piece in middle {
        let (part, after) = rest.split_once(piece)?;
        out.push(part);
        rest = after
    }
    out.push(rest.strip_suffix(last)?);
    // What stands for nothing says that another line fits better.
    out.iter().all(|x| !x.is_empty()).then_some(out)
}
fn filled(thai: &str, parts: &[&str]) -> String {
    let mut pieces = thai.split(HOLE);
    let mut out = pieces.next().unwrap_or("").to_owned();
    for piece in pieces {
        let digit = piece.chars().next().and_then(|c| c.to_digit(10));
        let (at, piece) = match digit {
            Some(d @ 1..) if (d as usize) <= parts.len() => (d as usize - 1, &piece[1..]),
            _ => (0, piece),
        };
        out += parts.get(at).unwrap_or(&"");
        out += piece
    }
    out
}
/// None: no line fits.
fn line(text: &str) -> Option<String> {
    let mut lines = lines().lines().filter(|l| !l.is_empty());
    while let (Some(english), Some(thai)) = (lines.next(), lines.next()) {
        if let Some(parts) = parts(english, text) {
            return Some(filled(thai.trim_start(), &parts));
        }
    }
    // The mistake is in a function that this line calls.
    let (name, inside) = text.strip_prefix("in ")?.split_once(": ")?;
    Some(format!("ใน {name}: {}", line(inside)?))
}
/// What it does not know stays English, and so does all of the program that is shown.
fn thai(e: &str) -> String {
    let (first, program) = match e.split_once("\n") {
        Some((first, rest)) => (first, format!("\n{rest}")),
        None => (e, String::new()),
    };
    let (text, code) = match first.rfind(" [T") {
        Some(at) if first.ends_with(']') => first.split_at(at),
        _ => (first, ""),
    };
    // The last line number is the one next to the message. A module is in front of its own.
    let numbered = |at: usize| {
        let (number, rest) = text[at + "line ".len()..].split_once(": ")?;
        let digits = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
        digits.then_some((&text[..at], number, rest))
    };
    let place = text.match_indices("line ").find_map(|(at, _)| numbered(at));
    let (before, message) = match place {
        Some((file, number, rest)) => (format!("{file}บรรทัด {number}: "), rest),
        None => (String::new(), text),
    };
    // A module says its own file and line after those of the program.
    if place.is_some() && message.contains(".tai: line ") {
        return format!("{before}{}{code}{program}", thai(message));
    }
    let (message, help) = match message.split_once(" — help: ") {
        Some((message, help)) => (message, Some(help)),
        None => (message, None),
    };
    let known = |x: &str| line(x).unwrap_or_else(|| x.to_owned());
    let help = help.map(|x| format!(" — วิธีแก้: {}", known(x)));
    let help = help.unwrap_or_default();
    format!("{before}{}{help}{code}{program}", known(message))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// All that the wrong programs of the tests say has a Thai line, for the mistake and the
    /// help.
    #[test]
    fn every_known_mistake_is_there() {
        let mut missing = vec![];
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/cases/bad");
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|x| x != "txt") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let first = text.lines().next().unwrap();
            let (_, rest) = first.split_once(": ").unwrap();
            let rest = &rest[..rest.rfind(" [T").unwrap()];
            for part in rest.split(" — help: ") {
                if line(part).is_none() {
                    missing.push(part.to_owned())
                }
            }
        }
        assert!(missing.is_empty(), "{}", missing.join("\n"));
    }
    #[test]
    fn lines_are_pairs() {
        let lines: Vec<_> = lines().lines().filter(|l| !l.is_empty()).collect();
        for pair in lines.chunks(2) {
            let [english, thai] = pair else {
                panic!("{pair:?}")
            };
            assert!(
                !english.starts_with(' ') && thai.starts_with("  "),
                "{pair:?}"
            );
            let holes = english.matches(HOLE).count();
            for n in 1..=holes {
                let named = thai.contains(&format!("{HOLE}{n}"));
                assert!(named || holes == 1 && thai.contains(HOLE), "{pair:?}");
            }
        }
    }
    #[test]
    fn whole_errors() {
        let e = "a.tai: line 2: unknown variable 'x' — help: Define the name before using it, e.g. total = 0 [T101]\n  2 | print(x)\n    |       ^";
        let wanted = "a.tai: บรรทัด 2: ไม่รู้จักชื่อ 'x' — วิธีแก้: ตั้งชื่อและให้ค่าก่อนใช้ เช่น total = 0 [T101]\n  2 | print(x)\n    |       ^";
        assert_eq!(thai(e), wanted);
        let inside = "main.tai: line 1: lib.tai: line 3: division by zero [T202]";
        let wanted = "main.tai: บรรทัด 1: lib.tai: บรรทัด 3: หารด้วยศูนย์ไม่ได้ [T202]";
        assert_eq!(thai(inside), wanted);
        assert_eq!(thai("nobody knows this"), "nobody knows this");
    }
}
