// The front end that is written in Tai, in the folder `front`. The one in Rust is what
// counts; `TAI_FRONT=tai` asks for this one, and the tests compare the two.
use super::*;
use std::cell::RefCell;

const FILES: [(&str, &str); 3] = [
    ("letters.tai", include_str!("../front/letters.tai")),
    ("lex.tai", include_str!("../front/lex.tai")),
    ("fmt.tai", include_str!("../front/fmt.tai")),
];
thread_local! {
    static OPEN: RefCell<Option<Vm>> = const { RefCell::new(None) };
}
pub fn wanted() -> bool {
    std::env::var("TAI_FRONT").is_ok_and(|x| x == "tai")
}
/// Calls one of its functions. It has its own `Vm`, so the program never meets its names.
fn call(name: &str, args: &[Value]) -> R<Value> {
    OPEN.with_borrow_mut(|open| {
        if open.is_none() {
            let files = FILES.map(|(name, src)| (name.to_owned(), src.to_owned()));
            let block = embed::block(&files)?;
            check::program(&block)?;
            let mut vm = Vm::default();
            vm.program(&block, false)?;
            *open = Some(vm)
        }
        let vm = open.as_mut().expect("it is open");
        vm.call_values(&Word::from(name), args)
    })
    .map_err(|e| format!("the front end in Tai: {e}"))
}
fn text(x: &str) -> Value {
    Value::String(x.into())
}
pub fn format(src: &str, indent: &str) -> R<String> {
    // Until the parser is in Tai too.
    parse(src)?;
    arrange(src, indent)
}
fn arrange(src: &str, indent: &str) -> R<String> {
    let done = call("format_program", &[text(src), text(indent)])?;
    let Value::Struct(done) = done else {
        return Err("the front end in Tai gave something else".into());
    };
    match (done.get("text"), done.get("error")) {
        (Some(Value::String(text)), Some(Value::String(e))) if e.is_empty() => Ok(text.to_string()),
        (_, Some(Value::String(e))) => Err(e.to_string()),
        _ => Err("the front end in Tai gave something else".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    /// The kind of every character outside ASCII and Thai, as `letters.tai` holds it: how far
    /// the range is from the one before, how long it is, and its kind.
    fn table() -> String {
        let kind = |c: u32| match char::from_u32(c) {
            Some(c) if name_start(c) => 2,
            Some(c) if unicode_ident::is_xid_continue(c) => 1,
            _ => 0,
        };
        let thai = 0xe00..0xe80;
        let (mut out, mut end, mut c) = (vec![], 128, 128);
        while c <= 0x10ffff {
            let (start, k) = (c, kind(c));
            c += 1;
            if k == 0 || thai.contains(&start) {
                continue;
            }
            while c <= 0x10ffff && kind(c) == k {
                c += 1
            }
            out.extend([start - end, c - start, k]);
            end = c
        }
        let out: Vec<_> = out.iter().map(u32::to_string).collect();
        out.join(" ")
    }
    /// `TAI_BLESS=1` writes the table for a new version of Unicode.
    #[test]
    fn letters_are_the_same() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/front/letters.tai");
        let src = fs::read_to_string(path).unwrap();
        let mark = "fn letter_table() -> String = ";
        let at = src.find(mark).unwrap() + mark.len();
        let new = format!("{}\"{}\"\n", &src[..at], table());
        if std::env::var_os("TAI_BLESS").is_some() {
            fs::write(path, new).unwrap();
            return;
        }
        assert!(src == new, "another version of Unicode");
        let Value::Array(ranges) = call("letter_ranges", &[]).unwrap() else {
            panic!()
        };
        // Every character up to the end of Thai, and both sides of every other range.
        let mut all: Vec<u32> = (0..0x3100).collect();
        for (i, x) in ranges.iter().enumerate() {
            if let (Value::Int(x), true) = (x, i % 3 < 2) {
                all.extend(x as u32 - 1..=x as u32 + 1)
            }
        }
        for c in all.into_iter().filter_map(char::from_u32) {
            let ask = |name: &str, more: &[Value]| {
                let args = [&[Value::Int(c as i64)], more].concat();
                matches!(call(name, &args).unwrap(), Value::Bool(true))
            };
            let ranges = [Value::Array(ranges.clone())];
            assert_eq!(ask("is_start", &ranges), name_start(c), "{c:?}");
            let part = name_start(c) || unicode_ident::is_xid_continue(c);
            assert_eq!(ask("is_part", &ranges), part, "{c:?}");
            assert_eq!(ask("is_space", &[]), c.is_whitespace(), "{c:?}");
        }
    }
    fn sources(dir: &Path, found: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, found)
            } else if let (Some(end), Ok(text)) = (path.extension(), fs::read_to_string(&path)) {
                let name = path.display().to_string();
                if end == "tai" {
                    found.push((name, text))
                } else if end == "md" {
                    let parts = text.split("```tai\n").skip(1);
                    let parts = parts.map(|x| x.split("```").next().unwrap().to_owned());
                    found.extend(parts.map(|x| (name.clone(), x)))
                }
            }
        }
    }
    /// Every program in the repository and in the guides.
    fn all() -> Vec<(String, String)> {
        let mut all = vec![];
        for dir in ["examples", "tests", "front", "docs"] {
            sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join(dir), &mut all)
        }
        for name in ["README.md", "LANGUAGE-TH.md"] {
            let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(name));
            let text = text.unwrap();
            let parts = text.split("```tai\n").skip(1);
            let parts = parts.map(|x| x.split("```").next().unwrap().to_owned());
            all.extend(parts.map(|x| (name.to_owned(), x)))
        }
        all.sort();
        assert!(all.len() > 250, "{}", all.len());
        all
    }
    #[test]
    fn programs_look_the_same() {
        for (name, src) in all() {
            assert_eq!(format(&src, "    "), fmt::format(&src, "    "), "{name}");
            let src = src.replace('\n', "\r\n");
            assert_eq!(format(&src, "\t"), fmt::format(&src, "\t"), "{name}");
        }
    }
    /// Words of a program with an unusual thing in some places.
    #[test]
    fn broken_programs_have_the_same_words() {
        let number = |name| std::env::var(name).ok().and_then(|x| x.parse::<u64>().ok());
        let mut seed = number("TAI_SEED").unwrap_or(1);
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let strange = [
            "\"", "\\", "\\n", "\\\"", "\\x", "\r", "\n", "\r\n", "0x", "0b1", "0b12", "0xfg",
            "1.", "1..2", "1.5e", "1e+", "2E-3", "//", "#", "/", "|", "|>", "->", "-", "=", "==",
            "!", "&", "&&", "ก็", "é", "e\u{301}", "\u{85}", "\u{2028}", "\u{a0}", "漢", "😀", "\0",
            "Array<", "<", ">=", ">", "f\"", ")", "}", "{", "[", "(",
        ];
        let all = all();
        for round in 0..number("TAI_COUNT").unwrap_or(2000) {
            let (name, src) = &all[next(all.len())];
            let mut x: Vec<char> = src.chars().collect();
            // A long one would take most of the time.
            let from = next(x.len().max(1));
            x = x.split_off(from.min(x.len()));
            x.truncate(400);
            for _ in 0..next(6) {
                let at = next(x.len() + 1);
                let to = (at + next(4)).min(x.len());
                x.splice(at..to, strange[next(strange.len())].chars());
            }
            let x: String = x.into_iter().collect();
            let place = format!("round {round}, {name}: {x:?}");
            let ours = words(&x);
            assert_eq!(ours, lex(&x), "{place}");
            // Without the look at the whole program, so that more of them get here.
            let theirs = fmt::arrange(&x, "    ");
            assert_eq!(arrange(&x, "    "), theirs, "{place}")
        }
    }
    fn words(src: &str) -> R<Vec<(usize, String)>> {
        let all = src.chars().map(|c| Value::Int(c as i64));
        let all = Value::Array(std::rc::Rc::new(all.collect::<Vec<_>>().into()));
        let Value::Struct(t) = call("lex", &[all])? else {
            panic!()
        };
        let all = ["lines", "texts", "error"].map(|n| t.get(n).unwrap());
        let [
            Value::Array(lines),
            Value::Array(texts),
            Value::String(error),
        ] = all
        else {
            panic!()
        };
        if !error.is_empty() {
            return Err(error.to_string());
        }
        let both = lines.iter().zip(texts.iter()).map(|x| match x {
            (Value::Int(n), Value::String(s)) => (n as usize, s.to_string()),
            _ => panic!(),
        });
        Ok(both.collect())
    }
}
