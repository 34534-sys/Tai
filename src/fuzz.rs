// Broken files and requests for everything that reads what somebody else wrote. Whatever is in
// them, the answer is a value or an error: no crash, no endless loop, no huge memory.
//
//     TAI_SEED=5 TAI_COUNT=100000 cargo test --release fuzz::
//
// Each round changes a good example in a few random places. A failure names its seed and
// round, which always gives the same bytes again.
use super::*;
use std::{fs, path::PathBuf};

struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = self.0;
        x = (x ^ x >> 30).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ x >> 27).wrapping_mul(0x94d049bb133111eb);
        x ^ x >> 31
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    /// Changes a few places, and takes parts out of the other examples.
    fn spoil(&mut self, good: &[Vec<u8>], words: &[&str]) -> Vec<u8> {
        let mut x = good[self.below(good.len())].clone();
        for _ in 0..1 + self.below(6) {
            let at = self.below(x.len() + 1);
            let to = (at + self.below(12)).min(x.len());
            match self.below(8) {
                0 if at < x.len() => x[at] ^= 1 << self.below(8),
                1 if at < x.len() => x[at] = self.next() as u8,
                2 => drop(x.drain(at..to)),
                3 => {
                    let part = x[at..to].to_vec();
                    let count = 1 + self.below(300);
                    drop(x.splice(at..at, part.repeat(count)))
                }
                4 => {
                    let other = &good[self.below(good.len())];
                    let from = self.below(other.len() + 1);
                    let part = &other[from..(from + self.below(200)).min(other.len())];
                    drop(x.splice(at..to, part.iter().copied()))
                }
                5 => x.truncate(at),
                _ => drop(x.splice(at..to, words[self.below(words.len())].bytes())),
            }
        }
        x
    }
}
/// Gives broken examples to `read`, which says whether it took them.
fn rounds(good: Vec<Vec<u8>>, words: &[&str], count: u64, mut read: impl FnMut(&[u8]) -> bool) {
    let number = |name| std::env::var(name).ok().and_then(|x| x.parse::<u64>().ok());
    let (seed, many) = (number("TAI_SEED").unwrap_or(1), number("TAI_COUNT"));
    for x in &good {
        assert!(read(x), "a good example: {}", String::from_utf8_lossy(x))
    }
    let mut taken = 0;
    let (count, start) = (many.unwrap_or(count), std::time::Instant::now());
    let mut slowest = std::time::Duration::ZERO;
    for round in 0..count {
        let x = Random(seed << 32 ^ round).spoil(&good, words);
        let begin = std::time::Instant::now();
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read(&x)));
        let Ok(done) = done else {
            panic!(
                "seed {seed}, round {round}: {:?}",
                String::from_utf8_lossy(&x)
            )
        };
        taken += done as u64;
        let time = begin.elapsed();
        assert!(
            time.as_secs() < 20,
            "seed {seed}, round {round} took {time:?}: {x:?}"
        );
        slowest = slowest.max(time)
    }
    println!(
        "{count} rounds, {taken} taken, slowest {slowest:?}, all {:?}",
        start.elapsed()
    )
}
fn text(x: &[u8]) -> Str {
    String::from_utf8_lossy(x).as_ref().into()
}
struct File(PathBuf);
impl File {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!("tai-fuzz-{}-{name}", std::process::id())))
    }
    fn with(&self, x: &[u8]) -> &str {
        fs::write(&self.0, x).unwrap();
        self.0.to_str().unwrap()
    }
}
impl Drop for File {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn good(all: &[&str]) -> Vec<Vec<u8>> {
    all.iter().map(|x| x.as_bytes().to_vec()).collect()
}

#[test]
fn programs() {
    let mut all = vec![];
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/examples");
    for file in fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|x| x == "tai") {
            all.push(fs::read(path).unwrap())
        }
    }
    all.sort();
    let words = [
        "(",
        ")",
        "[",
        "]",
        "{",
        "}",
        "\"",
        "\\",
        "#",
        "|>",
        "..",
        "-",
        "!",
        "=",
        "+=",
        "if ",
        "else",
        "while true {",
        "for x in ",
        "fn f(x) = ",
        "fn(x) = ",
        "fn(a, b = 1) { return ",
        "for i, x in ",
        "a = ",
        "0x",
        "0xffffffffffffffff",
        "0b2",
        "f(1)(2)",
        "struct S {",
        "return ",
        "break\n",
        "import x\n",
        "9223372036854775808",
        "1e999",
        "0.",
        "\n",
        "ก็",
        "\u{202e}",
        "\0",
        ",",
        ":",
        "x[1][2] = 3\n",
        "var ",
        "->",
        "Array<",
        "((((((((((",
        "[[[[[[[[[[",
        "!!!!!!!!!!",
        "----------",
    ];
    rounds(all, &words, 3000, |x| {
        let x = text(x);
        let Ok(block) = names::one_file(&x) else {
            return true;
        };
        // The notes and the explanations look at more of it.
        let done = check::notes(&block, false);
        done.map_err(|e| editor::render(&x, e)).is_ok() || true
    });
}
/// An editor reads the same program after every key.
#[test]
fn names_are_given_up() {
    let before = known_names();
    for _ in 0..5000 {
        parse("f = fn(x) = x\nprint(f(1))").unwrap();
    }
    assert!(known_names() < before + 4000, "{}", known_names());
}
/// Texts and numbers that become the other, and back again.
#[test]
fn codes_and_bytes() {
    let call = |f: fn(&[Value]) -> R<Value>, x: Value| f(&[x]);
    let words = ["-", "0x", "f", " ", "8000000000000000", "+", "_", "\0", "ก"];
    let all = [
        "ff",
        "-1f",
        "0xAB",
        " 7fffffffffffffff ",
        "-8000000000000000",
    ];
    rounds(good(&all), &words, 20_000, |x| {
        let Ok(n) = call(bits::parse_hex, Value::String(text(x))) else {
            return false;
        };
        let back = call(bits::hex, n.clone()).and_then(|x| call(bits::parse_hex, x));
        assert_eq!(back.unwrap(), n);
        true
    });
    let all = ["Hello", "ที่นี่ ภาษาไทย", "🙂 e\u{301}\0"];
    let words = ["\u{ff}", "\u{202e}", "ก็"];
    let file = File::new("bytes");
    rounds(good(&all), &words, 3000, |x| {
        let read = [Value::String(file.with(x).into())];
        let list = files::call("read_bytes", &read).unwrap();
        let Value::Array(numbers) = &list else {
            panic!("{list}")
        };
        assert_eq!(bits::bytes_of(numbers).unwrap(), x);
        let made = call(bits::from_bytes, list.clone());
        assert_eq!(made.is_ok(), std::str::from_utf8(x).is_ok());
        // Any bytes are numbers too, and some of these are no character.
        let _ = call(bits::from_codes, list.clone());
        let Ok(made) = made else { return false };
        assert_eq!(call(bits::to_bytes, made.clone()).unwrap(), list);
        let codes = call(bits::codes, made.clone()).unwrap();
        assert_eq!(call(bits::from_codes, codes).unwrap(), made);
        true
    });
}
#[test]
fn json() {
    let all = [
        r#"{"a":[1,2.5,-3e10,true,false,null],"ก":{"b":"\u0e01\n\"x\""},"c":[]}"#,
        r#"[{"id":1,"name":"a"},{"id":2,"name":"b"}]"#,
        "\"\\ud83d\\ude00\"",
        "-0.0",
    ];
    let words = [
        "[",
        "]",
        "{",
        "}",
        "\"",
        "\\u",
        "\\ud800",
        "\\",
        ",",
        ":",
        "1e400",
        "-",
        "0123",
        "null",
        "9223372036854775808",
        "[[[[[[[[[[[[[[[[[[[[",
        "{\"a\":{\"a\":",
        "\t",
        "\u{feff}",
    ];
    let call = |n: &str, x: Value| data::call(n, &[x], &[]);
    rounds(good(&all), &words, 20_000, |x| {
        let Ok(value) = call("json_decode", Value::String(text(x))) else {
            return false;
        };
        // What it writes means the same.
        let Ok(written) = call("json_encode", value.clone()) else {
            return true;
        };
        let again = call("json_decode", written.clone());
        assert!(again.as_ref() == Ok(&value), "{value} became {written}");
        true
    });
}
#[test]
fn tables() {
    let all = [
        "id,score,name,ok\n1,2.5,a,true\n2,3.5,b,false\n3,-1e3,,true\n",
        "a,b\r\n\"x,1\",\"say \"\"hi\"\"\"\r\n\"two\nlines\",2\r\n",
        "ชื่อ,ค่า\nก,1\nข,2\n",
        "x\n1\n2\n3\n4\n5\n6\n7\n8\n9\n",
    ];
    let words = [
        "\"",
        "\"\"",
        ",",
        "\n",
        "\r\n",
        "\r",
        "1e400",
        "nan",
        "-0",
        "9223372036854775808",
        "\u{feff}",
        "\0",
        " ",
        "true",
        ",,,,",
        "\n\n",
        "0x1",
        "1_000",
        "+1",
        ".5",
        "5.",
    ];
    let file = File::new("table.csv");
    rounds(good(&all), &words, 6000, |x| {
        let path = Value::String(file.with(x).into());
        let read = |workers| frame::call("read_csv", std::slice::from_ref(&path), workers);
        let (one, many) = (read(1), read(4));
        assert_eq!(
            one.as_ref().map(Value::to_string),
            many.as_ref().map(Value::to_string)
        );
        // Reading row by row finds as many rows.
        let rows = data::rows(path.clone()).and_then(|all| all.collect::<R<Vec<_>>>());
        if let (Ok(Value::Frame(df)), Ok(rows)) = (&one, &rows) {
            let count = frame::call("nrow", &[Value::Frame(df.clone())], 1).unwrap();
            assert_eq!(count, Value::Int(rows.len() as i64 - 1))
        }
        one.is_ok()
    });
}
#[test]
fn models() {
    let file = File::new("model.tnet");
    let call = |n: &str, args: &[Value]| nn::call(n, args, &mut Vm::default());
    let mut all = vec![];
    for sizes in [
        &[(2i64, 3i64), (3, 1)][..],
        &[(1, 1)],
        &[(8, 8), (8, 4), (4, 2)],
    ] {
        let mut layers = vec![];
        for (a, b) in sizes {
            layers.push(call("dense", &[Value::Int(*a), Value::Int(*b)]).unwrap());
            layers.push(call("relu", &[]).unwrap());
        }
        let net = call("sequential", &[Value::Array(Rc::new(layers.into()))]).unwrap();
        let _ = fs::remove_file(&file.0);
        let path = Value::String(file.0.to_str().unwrap().into());
        call("save", &[net, path]).unwrap();
        all.push(fs::read(&file.0).unwrap())
    }
    let int = |x: &i64| Value::Int(*x);
    let layer = |n: &str, args: &[i64]| call(n, &args.iter().map(int).collect::<Vec<_>>()).unwrap();
    let layers = vec![
        layer("conv", &[1, 2, 3, 2, 1]),
        layer("batch_norm", &[2]),
        layer("max_pool", &[2]),
        layer("dropout", &[0]),
        layer("flatten", &[]),
        layer("dense", &[2, 1]),
    ];
    let net = call("sequential", &[Value::Array(Rc::new(layers.into()))]).unwrap();
    let path = Value::String(file.0.to_str().unwrap().into());
    call("overwrite_model", &[net, path]).unwrap();
    all.push(fs::read(&file.0).unwrap());
    let words = [
        "\0\0\0\0",
        "\u{7f}\u{7f}\u{7f}\u{7f}",
        "\u{1}",
        "\u{1}\0\0\0",
    ];
    rounds(all, &words, 10_000, |x| {
        call("load", &[Value::String(file.with(x).into())]).is_ok()
    });
}
#[test]
fn images() {
    let file = File::new("picture.png");
    let path = file.0.to_str().unwrap().to_owned();
    let mut all = vec![];
    for (end, channels) in [("png", 1), ("png", 3), ("jpg", 1), ("jpg", 3)] {
        let path = path.replace("png", end);
        let data = (0..channels * 9 * 11)
            .map(|i| (i % 17) as f32 / 17.)
            .collect();
        let picture = tensor::make(vec![channels, 9, 11], data);
        pictures::overwrite_image(&[Value::String(path.as_str().into()), picture]).unwrap();
        all.push(fs::read(&path).unwrap());
        fs::remove_file(&path).unwrap()
    }
    let words = [
        "IHDR",
        "IDAT",
        "IEND",
        "PLTE",
        "tRNS",
        "eXIf",
        "\0\0\0\u{1}",
        "\u{7f}\u{7f}",
    ];
    rounds(all, &words, 10_000, |x| {
        pictures::decode(std::io::Cursor::new(x)).is_ok()
    });
}
#[test]
fn onnx_files() {
    let good = include_bytes!("../tests/models/branches.onnx").to_vec();
    let x = tensor::make(vec![1, 3, 12, 8], vec![0.5; 288]);
    let words = [
        "Conv",
        "MaxPool",
        "Slice",
        "axis",
        "pads",
        "\u{1}",
        "\u{7f}\u{7f}\u{7f}\u{7f}",
        "\0",
    ];
    let mut ran = 0;
    rounds(vec![good], &words, 10_000, |bytes| {
        let Ok(graph) = onnx::parse(bytes) else {
            return false;
        };
        ran += usize::from(graph.predict(&x, 1).is_ok());
        true
    });
    assert!(ran > 0)
}
#[test]
fn projects() {
    let all = [
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\ntai = \"1.0\"\n",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[permissions]\nread = [\"data\"]\nserve = true\n",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[permissions]\nwrite = [\"a\", \"b\"]\nrun = []\napp_data = [\"x\"]\n",
    ];
    let words = [
        "[",
        "]",
        "=",
        "\"",
        "{",
        "}",
        "[permissions]\n",
        "[permissions.read]\n",
        "permissions = 1\n",
        "read = ",
        "true",
        "..",
        "1",
        "[[package]]\n",
        "'''",
        "#",
        "name = \"",
        "\u{202e}",
    ];
    let folder = std::env::temp_dir().join(format!("tai-fuzz-{}-project", std::process::id()));
    fs::create_dir_all(folder.join("src")).unwrap();
    let main = folder.join("src/main.tai");
    fs::write(&main, "print(1)\n").unwrap();
    rounds(good(&all), &words, 6000, |x| {
        fs::write(folder.join("tai.toml"), x).unwrap();
        let limits = project::limits(&main);
        // Limits must not get lost on the way.
        if let Ok(None) = limits {
            let said = String::from_utf8_lossy(x);
            let line = |s: &str| s.trim_start().starts_with("[permissions]");
            let quoted = said.contains("'''") || said.contains("\"\"\"");
            assert!(quoted || !said.lines().any(line), "ignored: {said}")
        }
        if let Ok(Some((rules, _))) = &limits {
            let text = project::rules_text(&main).unwrap().unwrap();
            assert_eq!(&project::rules_from(&text).unwrap(), rules, "{text}")
        }
        limits.is_ok()
    });
    fs::remove_dir_all(folder).unwrap();
}
#[test]
fn requests() {
    use std::io::Write as _;
    let all = [
        "GET /a?b=1&c=%E0%B8%81 HTTP/1.1\r\nHost: localhost:80\r\n\r\n",
        "POST /x HTTP/1.1\r\nHost: 127.0.0.1:80\r\nContent-Length: 5\r\nContent-Type: text/plain\r\n\r\nhello",
    ];
    let words = [
        "\r\n",
        "\n",
        " ",
        ":",
        "Content-Length: 99999999999999999999\r\n",
        "Content-Length: -1\r\n",
        "Transfer-Encoding: chunked\r\n",
        "Host: evil\r\n",
        "HTTP/1.0",
        "%",
        "%zz",
        "%00",
        "\0",
        "..",
        "//",
        "?",
    ];
    let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let place = server.local_addr().unwrap();
    rounds(good(&all), &words, 1500, |x| {
        let mut from = std::net::TcpStream::connect(place).unwrap();
        let (mut to, _) = server.accept().unwrap();
        from.write_all(x).unwrap();
        // Nothing more will come, so nobody waits for it.
        from.shutdown(std::net::Shutdown::Write).unwrap();
        let done = web::request(&mut to, 80, 1 << 16, 400);
        if let Err(code) = &done {
            assert!((400..500).contains(code), "{code}")
        }
        done.is_ok()
    });
}
#[test]
fn forms_and_built_programs() {
    let all = ["a=1&b=%E0%B8%81+x&c=", "q=5"];
    let words = ["%", "%zz", "%f", "&", "=", "+", "%00", "%ff"];
    rounds(good(&all), &words, 20_000, |x| {
        html::call("form_decode", &[Value::String(text(x))]).is_ok()
    });
    let files = [
        ("a.tai", "fn one() = 1\n"),
        ("main.tai", "import a\nprint(one())\n"),
    ];
    let files = files.map(|(n, s)| (n.to_owned(), s.to_owned())).to_vec();
    let limited = embed::with_rules(
        embed::Options {
            sandbox: true,
            no_jit: true,
        },
        Some("[permissions]\n".into()),
        (files.clone(), vec![names::File::default(); files.len()]),
    );
    let all = [embed::encode(&files), embed::encode(&limited)];
    let open = all
        .iter()
        .map(|x| x[..x.len() - 32].to_vec())
        .collect::<Vec<_>>();
    rounds(
        open,
        &[
            "\0\0\0\0\0\0\0\0",
            "\u{1}\0\0\0\0\0\0\0",
            "[options]",
            "[permissions]",
            "[imports]",
            "a\t0\t1\n",
        ],
        20_000,
        |x| {
            use sha2::Digest as _;
            // The hash is right, so that the rest gets a look too.
            let whole = [x, sha2::Sha256::digest(x).as_slice()].concat();
            embed::decode(&whole).is_ok_and(|files| embed::block(&files).is_ok())
        },
    );
}
