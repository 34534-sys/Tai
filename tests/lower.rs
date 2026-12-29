// code/lower.tai, code/program.tai and the folder `run`: programs with no Rust inside. They must do
// what `tai run` does, down to the text and the line of a mistake.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
#[path = "lower/tool.rs"]
mod tool;
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn home() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}
/// A folder with the front end, the makers and the tool that joins them.
fn dir(name: &str) -> Dir {
    let path = std::env::temp_dir().join(format!("tai-lower-{}-{name}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let d = Dir(path);
    for from in ["front", "code"] {
        for f in fs::read_dir(home().join(from)).unwrap() {
            let f = f.unwrap();
            fs::copy(f.path(), d.0.join(f.file_name())).unwrap();
        }
    }
    let tool = "scripts/build_with_tai.tai";
    fs::copy(home().join(tool), d.0.join("tool.tai")).unwrap();
    d
}
fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}
/// Makes the programs `0.tai`, `1.tai`, ... as files `0`, `1`, ...
fn build(d: &Dir, cpu: &str, all: &[&str]) -> Output {
    build_with(d, &home().join("run"), cpu, all)
}
/// The maker, made by itself once: in a test build that takes two minutes, and every program after
/// it a moment.
fn maker() -> &'static Path {
    static MADE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        // One that is made already, for whoever changes the maker and tries it many times.
        if let Some(made) = std::env::var_os("TAI_MAKER") {
            return made.into();
        }
        let d = dir("maker");
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        c.current_dir(&d.0)
            .env("PATH", "/bin")
            .env("TAI_JIT", "always");
        c.args(["run", "tool.tai"]).arg(home().join("run"));
        let o = c.args(["arm64", "tool.tai", "maker"]).output().unwrap();
        assert!(o.status.success(), "{}", text(&o));
        let own = d.0.join("maker");
        Command::new("chmod").arg("+x").arg(&own).status().unwrap();
        // Outside the folder that goes away, and in one step: two test runs may meet here.
        let made = Path::new(env!("CARGO_TARGET_TMPDIR")).join("maker");
        fs::rename(&own, &made)
            .or_else(|_| fs::copy(&own, &made).map(|_| ()))
            .unwrap();
        made
    })
}
/// With the runner in another folder.
fn build_with(d: &Dir, runner: &Path, cpu: &str, all: &[&str]) -> Output {
    let mut c = Command::new(maker());
    c.current_dir(&d.0).env("PATH", "/bin");
    c.arg(runner).arg(cpu);
    for (i, src) in all.iter().enumerate() {
        fs::write(d.0.join(format!("{i}.tai")), src).unwrap();
        c.args([format!("{i}.tai"), i.to_string()]);
    }
    c.output().unwrap()
}
/// macOS looks at every new program for a second. This one runs them all.
fn loader(d: &Dir, cpu: &str) {
    let mut c = Command::new("clang");
    let cpu = cpu.rsplit('-').next().unwrap();
    c.args(["-w", "-O1", "-arch", cpu, "-o", "load"])
        .arg(home().join("tests/load.c"));
    let o = c.current_dir(&d.0).output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
}
/// Every CPU this Mac can run, the mode with guards, and the files for Linux and Windows, at the same time.
/// load.c does what Linux and Windows do otherwise than a Mac. Real ones are still to be tried.
fn same(name: &str, all: &[&str]) {
    let mut c = Command::new("arch");
    let other = c.args(["-x86_64", "/usr/bin/true"]).status();
    let mut cpus = vec!["arm64", "arm64-guard", "linux-arm64"];
    match other.unwrap().success() {
        true => cpus.extend(["x86_64", "linux-x86_64", "windows-x86_64"]),
        false => eprintln!("x86-64 not tried: this Mac has no Rosetta"),
    }
    // Many programs are divided over a few builds.
    let size = all.len().div_ceil(3).max(12);
    std::thread::scope(|s| {
        for cpu in cpus {
            for (part, all) in all.chunks(size).enumerate() {
                s.spawn(move || same_on(&format!("{name}-{cpu}-{part}"), cpu, all));
            }
        }
    })
}
fn same_on(name: &str, cpu: &str, all: &[&str]) {
    same_with(name, cpu, &[], all)
}
/// With the files of modules next to the programs.
fn same_with(name: &str, cpu: &str, modules: &[(&str, &str)], all: &[&str]) {
    let d = dir(name);
    for (file, src) in modules {
        fs::write(d.0.join(file), src).unwrap();
    }
    let o = build(&d, cpu, all);
    assert!(o.status.success(), "{}", text(&o));
    loader(&d, cpu.trim_end_matches("-guard"));
    for (i, src) in all.iter().enumerate() {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        let file = format!("{i}.tai");
        let known = c.args(["run", &file]).current_dir(&d.0).output().unwrap();
        let mut c = Command::new(d.0.join("load"));
        let own = c.arg(i.to_string()).current_dir(&d.0).output().unwrap();
        assert_eq!(text(&own), text(&known), "{cpu}\n{src}");
        assert_eq!(own.status.code(), known.status.code(), "{cpu}\n{src}");
    }
}
#[test]
fn numbers_and_ways() {
    same(
        "numbers",
        &[
            "print(1, -5 / 2, -5 % 3, 7 % -4, 5.5 % 2.0, -7.5 % 2.0, 3 / 2.0, 1 == 1.0, 1 == true, true != false)\nprint()\nprint(-9223372036854775807 - 1, 9223372036854775807)\n",
            "print(int(2.7), int(-2.7), round(2.5), round(-2.5), round(0.49999999999999994), abs(-3), min(3, 4, -1), max(3, 9, 4), sqrt(2.0), sqrt(-1.0), f64(3))\n",
            "print(bit_and(-1, 12), bit_or(5, 8), bit_xor(-1, 3), bit_not(0), shift_left(1, 63), shift_right(-64, 3), shift_right(-1, 63))\n",
            "fn fib(n: Int) -> Int {\n    if n < 2 { return n }\n    return fib(n - 1) + fib(n - 2)\n}\nprint(fib(20))\n",
            "fn f(n: Int) -> Int { if n > 2 { return 1 } else { return 2 } }\nvar all = 0\nfor k in 0..4 {\n    for j in k..4 {\n        if j == 2 { continue }\n        if j == 3 { break }\n        all += j * 10 + f(k + j)\n    }\n}\nprint(all)\nfor i in 5..2 { print(i) }\n",
            "for i in 0..9 {\n    if i == 1 { continue }\n    if i == 4 { break }\n    print(i)\n}\nvar n = 0\nwhile n < 9 {\n    n += 1\n    if n == 2 { continue }\n    if n == 5 { break }\n    print(n)\n}\n",
            "var x = 1\nif true {\n    var x = 7\n    x += 1\n    print(x)\n}\nprint(x)\nvar n = 10\nwhile n > 0 && x < 100 {\n    n -= 3\n    x = x * 3\n}\nprint(n, x)\n",
            // What has an effect happens once, and in order.
            "fn show(x: Int) -> Int {\n    print(x)\n    return x\n}\nif show(4) % 2 == 0 { print(show(1) - show(2) * show(3)) }\nprint(show(5) % 8 != 0, show(6) > 9 && show(7) > 0, show(8) > 0 || show(9) > 0)\n",
            // Nine whole numbers and nine others: more than there are registers for.
            "fn f(a: Int, b: Float64, c: Int, d: Float64, e: Int, f: Float64, g: Int, h: Float64, i: Int, j: Float64, k: Int, l: Float64, m: Int, n: Float64, o: Int, p: Float64, q: Int, r: Float64) -> Float64 {\n    return a + b * c - d * e + f * g - h * i + j * k - l * m + n * o - p * q + r\n}\nprint(f(1, 2.0, 3, 4.0, 5, 6.0, 7, 8.0, 9, 10.0, 11, 12.0, 13, 14.0, 15, 16.0, 17, 18.5))\n",
            "fn nothing() { }\nfn say(x: Bool) { if x { print(1) } else { print(2) } }\nnothing()\nsay(true)\nprint(nothing())\nsay(false)\n",
        ],
    )
}
/// The kind of a place is known only while the program runs, in a loop that owns the Array and may
/// go round no time at all. The Array is used after the loop.
#[test]
fn places_of_unknown_kind_in_a_loop() {
    let body = |type_: &str, first: &str, change: &str| {
        format!(
            "fn f(n: Int) -> Array<{type_}> {{\n    var ys: Array<{type_}> = {first}\n    xs: Array = [0, 1]\n    for i in 0..n {{\n        k = xs[i % 2]\n        {change}\n    }}\n    return ys\n}}\nprint(f(0))\nprint(f(1), f(3))\n"
        )
    };
    let whole = |change: &str| body("Int", "[1, 1, 1]", change);
    let all = [
        whole("ys[k] = i"),
        whole("ys[k] += i"),
        whole("ys = set_at(ys, k, i)"),
        whole("for j in xs { ys[j] = i }"),
        whole("if i > 0 { ys[k] = k }"),
        whole("ys[k] = i\n        ys = push(ys, i)"),
        whole("ys[xs[1] + i] = 5"),
        body("Bool", "[true, false, true]", "ys[k] = i > 0"),
        body("Float64", "[1.0, 2.0, 3.5]", "ys[k] = f64(i)"),
        format!(
            "struct P {{ x: Int, a: Array<Int> }}\n{}",
            body("P", "[P(1, [1]), P(2, [2])]", "ys[k] = P(i, [i])")
        ),
    ];
    same("places", &all.each_ref().map(|x| &**x));
}
#[test]
fn short_texts_of_numbers() {
    let src = "print(5.0, -0.5, 0.1, 0.30000000000000004, 1e21, 1e-7, 123456789.125, 1e23, 9007199254740993.0)\nprint(1.7976931348623157e308, 2.2250738585072014e-308, 5e-324, 1e999, -1e999, 1e999 - 1e999)\nprint(pow(2.0, 0.0 - 25.0), pow(2.0, 100.0), 0.0 - 0.0)\nfn next(x: Int) -> Int = (x * 1103515245 + 12345) % 2147483648\nvar s = 7\nfor i in 0..3000 {\n    s = next(s)\n    a = s\n    s = next(s)\n    e = s / 1024 % 2140 - 1090\n    x = f64(a) * 4194304.0 + f64(s / 512)\n    print(x * pow(2.0, f64(e / 2)) * pow(2.0, f64(e - e / 2)), f64(a % 100000) / 1000.0, -f64(a) / 7.0)\n}\n";
    same("texts", &[src])
}
#[test]
fn mistakes_say_the_same() {
    same(
        "mistakes",
        &[
            "fn f(x: Int) -> Int {\n    y = x + 1\n    return y * 4611686018427387904\n}\nprint(f(0))\nprint(f(3))\n",
            "print(9223372036854775807 + 1)\n",
            "x = -9223372036854775807 - 1\nprint(1)\nprint(x / -1)\n",
            "x = -9223372036854775807 - 1\ny = -1\nif true {\n\n\n\n\n    print(x % y)\n}\n",
            "z = 0\nprint(5 / z)\n",
            "z = 0.0\nprint(5 % z)\n",
            "print(5 / 0)\n",
            "print(int(1e30))\n",
            "print(round(1e999))\n",
            "print(int(sqrt(-1.0)))\n",
            "print(shift_left(1, 64))\n",
            "fn any(v) = [v, 1][0]\nprint(map(any(\"ab\"), fn(x) = x))\n",
            "struct P { x: Int, name: String }\nfn any(v) = [v, 1, \"a\"][0]\nprint(P(any(\"a\"), any(5)))\n",
            "n = -1\nprint(shift_right(1, n))\n",
            "fn f(x: Int) -> Int {\n    if x == 0 { return 0 }\n    return f(x - 1) + 1\n}\nprint(f(9999))\nprint(f(10000))\n",
            "fn even(x: Int) -> Bool {\n    if x == 0 { return true }\n    return odd(x - 1)\n}\nfn odd(x: Int) -> Bool = x != 0 && even(x - 1)\nprint(even(9001))\nprint(even(20000))\n",
        ],
    )
}
const TEXTS: &str = "\
fn twice(s: String) -> String = s + s
fn longest(a: String, b: String) -> String {
    if len(a) >= len(b) { return a }
    return b
}
x = 3
s = \"กา\"
print(f\"a{x}b{s}{1.5}\", len(s), str(x) + \"z\", s != \"ข\", s == \"กา\", \"a\" + \"b\")
var all = \"\"
for i in 0..200 {
    part = twice(str(i))
    if i == 13 { continue }
    all += part + \",\"
    if i == 170 { break }
}
print(all, len(all), longest(all, s) == all, longest(\"x\", twice(\"y\")))
print(contains(all, \"1515\"), starts_with(all, \"00\"), ends_with(all, \"18\"), \"a\" == 1, \"a\" != 1)
var t = s
t = t + t
t = \"q\" + t
u = t
t += \"!\"
t = twice(t) + t
print(t, u, true, str(true) + str(twice(\"a\") != \"ab\"), contains(\"\", \"\"), contains(\"a\", \"ab\"))
for i in 0..12 { t += t }
print(len(t), t == t + \"\", ends_with(t, \"กา!\"))
print(t)
";
#[test]
fn texts() {
    same(
        "text",
        &[
            TEXTS,
            "fn f(s: String) -> String {\n    if len(s) > 3 { fail(\"ยาวไป: \" + s) }\n    return s + \"x\"\n}\nvar s = \"\"\nwhile true { s = f(s) }\n",
            // Joined in parts, but what has an effect still happens in order.
            "fn say(s: String) -> String {\n    print(\"<\" + s)\n    return s\n}\nvar t = say(\"a\") + (say(\"b\") + say(\"c\") + (say(\"d\") + str(1 + 2)))\nu = t\nt += \"-\" + t + (str(2.5) + u)\nt = t + (say(\"e\") + t)\nprint(t, u, \"n\" + str(3 + 4) + str(-9223372036854775807 - 1) + str(1 < 2) + str(\"ก\"))\n",
            "x = 3\nassert(x == 3)\nassert(x == 4)\n",
            "fn nothing() { }\nprint(str(nothing()), f\"{nothing()}{1.0}{1 < 2}\")\nstr(5) + \"a\"\n",
        ],
    )
}
/// Array, Dict, struct and enum. Most of the programs stop with a mistake.
#[test]
fn values_of_every_kind() {
    let all: Vec<_> = include_str!("lower.txt")
        .split("\n----\n")
        .map(|x| format!("{}\n", x.trim_end()))
        .collect();
    same("values", &all.iter().map(|x| &**x).collect::<Vec<_>>())
}
/// A folder with files, links and names that do not exist. What is in it afterwards.
fn files(d: &Path) {
    use std::os::unix::fs::{PermissionsExt, symlink};
    fs::create_dir_all(d.join("d/sub/deep")).unwrap();
    for (name, body) in [
        ("f.txt", "x"),
        ("d/one.txt", "ก\n"),
        ("d/sub/two.csv", "1"),
        ("d/sub/deep/.z", "3"),
        ("ro.txt", "r"),
        ("p.txt", "p"),
    ] {
        fs::write(d.join(name), body).unwrap()
    }
    fs::write(d.join("bad.txt"), b"\xff").unwrap();
    for (to, name) in [("nowhere", "l"), ("d/one.txt", "good"), ("d", "dl")] {
        symlink(to, d.join(name)).unwrap()
    }
    for (name, mode) in [("ro.txt", 0o444), ("p.txt", 0o600)] {
        fs::set_permissions(d.join(name), fs::Permissions::from_mode(mode)).unwrap()
    }
}
fn what_is_in(d: &Path, all: &mut Vec<String>) {
    use std::os::unix::fs::MetadataExt;
    for f in fs::read_dir(d).unwrap() {
        let f = f.unwrap().path();
        let about = fs::symlink_metadata(&f).unwrap();
        let body = match about.is_file() {
            true => fs::read(&f).unwrap(),
            false => vec![],
        };
        all.push(format!("{f:?} {:o} {body:?}", about.mode()));
        if about.is_dir() {
            what_is_in(&f, all)
        }
    }
    all.sort()
}
/// What `[permissions]` says in tai.toml, if the first line gives it.
fn rules_of(src: &str) -> Option<String> {
    let (rules, _) = src.strip_prefix("//rules ")?.split_once('\n').unwrap();
    let mut toml = String::from("[package]\nname = \"a\"\nversion = \"0.1.0\"\n[permissions]\n");
    for key in ["read", "write", "run", "app_data", "secrets"] {
        let found = rules.split_once(&format!("\"{key}\": "));
        let list = found.map_or("[]", |(_, x)| &x[..=x.find(']').unwrap()]);
        toml += &format!("{key} = {list}\n")
    }
    if rules.contains("\"serve\": true") {
        toml += "serve = true\n"
    }
    Some(toml)
}
/// Files, other programs, the keyboard and `[permissions]`, which a program gives in its first
/// line. Each program finds the same folder, and must leave the same one behind.
#[test]
fn files_and_programs() {
    let all: Vec<_> = include_str!("lower_files.txt")
        .split("\n----\n")
        .map(|x| format!("{}\n", x.trim_end()))
        .collect();
    let all: Vec<_> = all.iter().map(|x| &**x).collect();
    std::thread::scope(|s| {
        for cpu in ["arm64", "arm64-guard", "linux-arm64", "windows-x86_64"] {
            for (part, all) in all.chunks(all.len().div_ceil(3)).enumerate() {
                s.spawn(move || same_with_files(&format!("files-{cpu}-{part}"), cpu, all));
            }
        }
    })
}
/// How many values stand between the parentheses that open at `at`.
fn values_at(s: &[u8], at: usize) -> usize {
    let (mut depth, mut commas, mut some) = (0, 0, false);
    for &c in &s[at..] {
        match c {
            b'(' | b'[' | b'{' => {
                some |= depth > 0;
                depth += 1
            }
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            b',' if depth == 1 => commas += 1,
            c => some |= !c.is_ascii_whitespace(),
        }
    }
    commas + usize::from(some)
}
/// Functions near the machine take what is in the registers, and nothing says that a value was not
/// given. The product in the slope of a layer once took such a number for "no library of the system".
#[test]
fn calls_near_the_machine_give_every_value() {
    let mut all = vec![];
    for folder in ["run", "sys", "tool"] {
        for f in fs::read_dir(home().join(folder)).unwrap() {
            let f = f.unwrap().path();
            let name = f.file_name().unwrap().to_string_lossy().into_owned();
            if !name.ends_with(".tai") || (folder == "tool" && !name.starts_with("host")) {
                continue;
            }
            // Without texts and comments, in lines as they are.
            let (mut out, mut text, mut comment, mut escaped) = (vec![], false, false, false);
            let src = fs::read(&f).unwrap();
            for (i, &c) in src.iter().enumerate() {
                comment = (comment || (!text && src[i..].starts_with(b"//"))) && c != b'\n';
                let quote = c == b'"' && !escaped && !comment;
                let hidden = comment || (text && !quote);
                out.push(if hidden && c != b'\n' { b'_' } else { c });
                text ^= quote;
                escaped = text && c == b'\\' && !escaped;
            }
            all.push((format!("{folder}/{name}"), out))
        }
    }
    let word = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_';
    // Name, whether it is made there, line and values.
    let mut found = vec![];
    for (file, s) in &all {
        for at in (1..s.len()).filter(|&i| s[i] == b'(' && word(&s[i - 1])) {
            let from = s[..at].iter().rposition(|c| !word(c)).map_or(0, |i| i + 1);
            let line = s[..at].iter().filter(|c| **c == b'\n').count() + 1;
            let name = String::from_utf8_lossy(&s[from..at]).into_owned();
            let made = s[..from].ends_with(b"fn ");
            found.push((name, made, format!("{file}:{line}"), values_at(s, at)))
        }
    }
    let mut takes: HashMap<&str, Vec<usize>> = HashMap::new();
    for (name, _, _, count) in found.iter().filter(|x| x.1) {
        takes.entry(name).or_default().push(*count)
    }
    let wrong: Vec<_> = found
        .iter()
        // In run/lanes.tai this is the word for a byte of every lane.
        .filter(|x| !(x.0 == "put_byte" && x.2.starts_with("run/lanes.tai")))
        .filter(|x| takes.get(&*x.0).is_some_and(|all| !all.contains(&x.3)))
        .collect();
    assert!(takes.len() > 1000, "{}", takes.len());
    assert!(wrong.is_empty(), "{wrong:#?}");
}
/// Tables and CSV files. Each program makes the files that it reads.
#[test]
fn tables() {
    on_both_cpus("tables", include_str!("lower_tables.txt"))
}
/// Decimals of every kind against Python, with ties and the edges of Float64.
#[test]
fn decimals_are_the_nearest() {
    let Ok(maker) = std::env::var("TAI_MAKER") else {
        return;
    };
    std::thread::scope(|s| {
        for (cpu, count) in [
            ("arm64", "20000"),
            ("arm64-guard", "1000"),
            ("x86_64", "5000"),
        ] {
            let maker = &maker;
            s.spawn(move || {
                let mut c = Command::new("python3");
                c.arg(home().join("scripts/check_reals.py"))
                    .args([maker, "1", count]);
                let o = c.env("TAI_CPU", cpu).output().unwrap();
                assert!(o.status.success(), "{}", text(&o));
            });
        }
    });
}
/// Charts, web pages and forms.
#[test]
fn pages() {
    on_both_cpus("pages", include_str!("lower_pages.txt"))
}
/// Windows of AppKit, driven by `window_test`. scripts/check_windows.py makes more of them.
/// tests/window.rs and tests/browser.rs try programs of the maker too when TAI_MAKER is set.
#[test]
fn windows() {
    let check = home().join("scripts/window_page.py");
    let o = Command::new("python3").arg(check).arg("check").output();
    let o = o.unwrap();
    assert!(o.status.success(), "{}", text(&o));
    on_both_cpus("windows", include_str!("lower_windows.txt"))
}
/// A window in a browser: every route once, and a mistake in the handler that ends the program.
#[test]
fn windows_in_a_browser() {
    use std::io::{BufRead, BufReader, Read, Write};
    let d = dir("browser");
    let src = r#"fn h(event: Dict) -> Dict {
    print(event)
    if event.action == "bad" { return {"message": 1 / 0} }
    return {"message": event.text, "rows": [{"n": 1}], "state": 5}
}
window({"buttons": ["go", "bad"], "columns": ["n"]}, h)
"#;
    let post = |path: &str, body: &str| {
        let n = body.len();
        format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nX-Tai-Token: TOKEN\r\nContent-Length: {n}\r\n\r\n{body}"
        )
    };
    let get = |path: &str| format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\n\r\n");
    let asked = [
        get("/?t=TOKEN"),
        get("/"),
        get("/app.js?t=TOKEN"),
        get("/app.css?t=TOKEN"),
        get("/none?t=TOKEN"),
        get("/favicon.ico"),
        get("/launch/1"),
        get("/?t=TOKEN").replace("GET", "HEAD"),
        get("/?t=TOKEN").replace("127.0.0.1", "localhost"),
        post("/event", r#"{"action":"open"}"#),
        post("/event", r#"{"action":"go","text":"ไทย","row":0}"#),
        post("/event", r#"{"action":"go","row":1}"#),
        post("/event", r#"{"action":"go","text":5}"#),
        post("/event", "[1"),
        post("/close?grace=1", ""),
        post("/event", r#"{"action":"bad"}"#),
    ];
    let mut known: Option<(String, String, Vec<String>)> = None;
    let mut c = Command::new("arch");
    let other = c.args(["-x86_64", "/usr/bin/true"]).status().unwrap();
    for cpu in [
        "",
        "arm64",
        "arm64-guard",
        "linux-arm64",
        "x86_64",
        "windows-x86_64",
    ] {
        if cpu.ends_with("x86_64") && !other.success() {
            continue;
        }
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        c.args(["run", "0.tai"]);
        fs::write(d.0.join("0.tai"), src).unwrap();
        if !cpu.is_empty() {
            let o = build(&d, cpu, &[src]);
            assert!(o.status.success(), "{}", text(&o));
            let own = d.0.join("0");
            Command::new("chmod").arg("+x").arg(&own).status().unwrap();
            c = Command::new(&own);
            if cpu.contains("linux") || cpu.contains("windows") {
                loader(&d, cpu);
                c = Command::new(d.0.join("load"));
                c.arg(own);
            }
        }
        c.current_dir(&d.0);
        c.env("TAI_WINDOW", "browser").env("TAI_NO_BROWSER", "1");
        c.stdout(std::process::Stdio::piped());
        let mut p = c.stderr(std::process::Stdio::piped()).spawn().unwrap();
        let mut told = BufReader::new(p.stderr.take().unwrap());
        let mut first = String::new();
        told.read_line(&mut first).unwrap();
        let (place, token) = first.trim_end().split_once("/?t=").unwrap();
        let port = place.rsplit(':').next().unwrap();
        let answers = asked.iter().map(|x| {
            let mut s = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
            let x = x.replace("PORT", port).replace("TOKEN", token);
            s.write_all(x.as_bytes()).unwrap();
            let mut out = Vec::new();
            let _ = s.read_to_end(&mut out);
            let out = String::from_utf8(out).unwrap();
            out.replace(token, "TOKEN").replace(port, "PORT")
        });
        let answers: Vec<_> = answers.collect();
        let (mut said, mut printed) = (String::new(), String::new());
        told.read_to_string(&mut said).unwrap();
        let mut out = p.stdout.take().unwrap();
        out.read_to_string(&mut printed).unwrap();
        assert!(!p.wait().unwrap().success(), "{cpu}: {said}");
        let all = (said, printed, answers);
        match &known {
            None => known = Some(all),
            Some(x) => assert_eq!(*x, all, "{cpu}"),
        }
    }
}
/// `serve`: the same requests, right and wrong, to both. scripts/check_serve.py makes more of them.
#[test]
fn serving() {
    use std::io::{BufRead, BufReader, Read, Write};
    let d = dir("serving");
    let modules = "fn inner(x) { return 100 / x }\n";
    let src = r#"import two
fn api(req) {
    if req.path == "/echo" { return json_response(200, req) }
    if req.path == "/code" { return text_response(parse_int(req.query), "ผล") }
    if req.path == "/page" { return html_response(200, html_page("ก", [element("p", {}, req.body)])) }
    if req.path == "/css" { return css_response(200, "p {}") }
    if req.path == "/none" { return {"status": 200} }
    if req.path == "/module" { return json_response(200, inner(0)) }
    if req.path == "/deep" { return api(req) }
    return json_response(200, 1 / len(req.query))
}
print(attempt(serve_n(70000, 1, api)).error, attempt(serve_n(1, 0, api)).error)
serve_n(0, COUNT, api)
print("end")
"#;
    let get = |x: &str| format!("GET {x} HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\n\r\n");
    let post = |head: &str, body: &str| {
        format!("POST /echo HTTP/1.1\r\nHost: localhost:PORT\r\n{head}\r\n\r\n{body}")
    };
    let asked = [
        get("/echo?a=1"),
        get("/code?204"),
        get("/code?205"),
        get("/code?304"),
        get("/code?599"),
        get("/code?600"),
        get("/page"),
        get("/css"),
        get("/none"),
        get("/module"),
        get("/deep"),
        get("/a'b\"c"),
        get("/echo").replace("GET", "HEAD"),
        get("/echo").replace("GET", "TRACE"),
        get("/echo").replace("PORT", "1"),
        get("/echo").replace("\r\n\r\n", "\r\nOrigin: http://example.org\r\n\r\n"),
        get("/ก"),
        post("Content-Length: 9", "ไทย"),
        post("Content-Length: 9", "ไท"),
        post("content-length: 1048577", ""),
        post("Transfer-Encoding: chunked", ""),
        post("Expect: 100-continue", ""),
        post("X: 1", ""),
        post(&format!("X: {}", "a".repeat(16400)), ""),
        "nothing".into(),
    ];
    fs::write(d.0.join("two.tai"), modules).unwrap();
    let mut c = Command::new("arch");
    let other = c.args(["-x86_64", "/usr/bin/true"]).status().unwrap();
    let mut known: Option<(String, String, Vec<String>)> = None;
    for cpu in [
        "",
        "arm64",
        "arm64-guard",
        "linux-arm64",
        "x86_64",
        "windows-x86_64",
    ] {
        if cpu.ends_with("x86_64") && !other.success() {
            continue;
        }
        let src = src.replace("COUNT", &asked.len().to_string());
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        c.args(["run", "0.tai"]);
        fs::write(d.0.join("0.tai"), &src).unwrap();
        if !cpu.is_empty() {
            let o = build(&d, cpu, &[&src]);
            assert!(o.status.success(), "{}", text(&o));
            let own = d.0.join("0");
            Command::new("chmod").arg("+x").arg(&own).status().unwrap();
            c = Command::new(&own);
            if cpu.contains("linux") || cpu.contains("windows") {
                loader(&d, cpu);
                c = Command::new(d.0.join("load"));
                c.arg(own);
            }
        }
        c.current_dir(&d.0);
        c.stdout(std::process::Stdio::piped());
        let mut p = c.stderr(std::process::Stdio::piped()).spawn().unwrap();
        let mut told = BufReader::new(p.stderr.take().unwrap());
        let mut first = String::new();
        told.read_line(&mut first).unwrap();
        let port = first.trim_end().rsplit(':').next().unwrap().to_owned();
        let answers = asked.iter().map(|x| {
            let place = format!("127.0.0.1:{port}");
            let mut s = std::net::TcpStream::connect(place).unwrap();
            s.write_all(x.replace("PORT", &port).as_bytes()).unwrap();
            let _ = s.shutdown(std::net::Shutdown::Write);
            let mut out = Vec::new();
            // The server may close with bytes it did not read.
            let _ = s.read_to_end(&mut out);
            String::from_utf8(out).unwrap().replace(&port, "PORT")
        });
        let answers: Vec<_> = answers.collect();
        let (mut said, mut printed) = (String::new(), String::new());
        told.read_to_string(&mut said).unwrap();
        let mut out = p.stdout.take().unwrap();
        out.read_to_string(&mut printed).unwrap();
        assert!(p.wait().unwrap().success(), "{cpu}: {said}");
        let all = (said, printed, answers);
        match &known {
            None => known = Some(all),
            Some(x) => assert_eq!(*x, all, "{cpu}"),
        }
    }
}
/// Tensor, Matrix and Float32.
#[test]
fn tensors() {
    on_both_cpus("tensors", include_str!("lower_tensors.txt"));
    // The library of the system does large products unless workers are set, and it adds in another
    // order for each kind of processor. So the core on ARM is no measure for those on x86-64.
    let all = include_str!("lower_products.tai");
    let ours = all.replace("try_all(0)\n", "");
    assert_ne!(ours, all);
    same_with_files("products-arm64", "arm64", &[all]);
    on_both_cpus("products", &ours)
}
/// Products on the GPU, where there is one, and what happens without it. scripts/check_tensors.py and
/// check_training.py with TAI_METAL=1 make more, and check_metal.py knows the numbers.
#[test]
fn products_on_the_gpu() {
    on_both_cpus("gpu", include_str!("lower_gpu.txt"))
}
/// Gradients and networks. Some of the programs come from scripts/check_training.py.
#[test]
fn training() {
    on_both_cpus("training", include_str!("lower_training.txt"))
}
/// The advice after a mistake that ends the program, with the line of the program although the
/// mistake is in lib/.
#[test]
fn advice() {
    on_both_cpus("advice", include_str!("lower_advice.txt"))
}
/// Models in files, right and damaged. Those in tests/models/strange come from
/// scripts/check_onnx_files.py.
#[test]
fn models_in_files() {
    on_both_cpus("models", include_str!("lower_models.txt"))
}
/// PNG and JPEG. Those in tests/pictures come from scripts/check_pictures.py, some of them damaged.
#[test]
fn pictures() {
    on_both_cpus("pictures", include_str!("lower_pictures.txt"))
}
/// SQLite of the system, in memory and in files, with and without `[permissions]`.
#[test]
fn databases() {
    on_both_cpus("databases", include_str!("lower_databases.txt"))
}
fn on_both_cpus(name: &str, all: &str) {
    let all: Vec<_> = all
        .split("\n----\n")
        .map(|x| format!("{}\n", x.trim_end()))
        .collect();
    let all: Vec<_> = all.iter().map(|x| &**x).collect();
    let mut cpus = vec!["arm64", "arm64-guard"];
    if name != "gpu" {
        cpus.push("linux-arm64")
    }
    let mut c = Command::new("arch");
    if c.args(["-x86_64", "/usr/bin/true"])
        .status()
        .unwrap()
        .success()
    {
        cpus.push("x86_64");
        if name != "gpu" {
            cpus.push("windows-x86_64")
        }
    }
    std::thread::scope(|s| {
        for cpu in cpus {
            for (part, all) in all.chunks(all.len().div_ceil(3)).enumerate() {
                s.spawn(move || same_with_files(&format!("{name}-{cpu}-{part}"), cpu, all));
            }
        }
    })
}
fn same_with_files(name: &str, cpu: &str, all: &[&str]) {
    // `d/sub/q/.` is a new file `d/sub/q` for Windows and a folder that is not there for a Mac, whose
    // core gives the wanted answer here. scripts/check_system.py compares it on a real Windows.
    let all: Vec<_> = all
        .iter()
        .map(|x| match cpu.starts_with("windows") {
            true => x.replace("\"d/sub/q/.\"", "\"d/sub/q/a\""),
            false => x.to_string(),
        })
        .collect();
    let d = dir(name);
    let mut c = Command::new(maker());
    c.current_dir(&d.0).env("PATH", "/bin");
    c.arg(home().join("run")).arg(cpu);
    for (i, src) in all.iter().enumerate() {
        let app = d.0.join(format!("app{i}"));
        fs::create_dir(&app).unwrap();
        fs::write(app.join(format!("{i}.tai")), src).unwrap();
        if let Some(toml) = rules_of(src) {
            fs::write(app.join("tai.toml"), toml).unwrap()
        }
        c.args([format!("app{i}/{i}.tai"), i.to_string()]);
    }
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    loader(&d, cpu.trim_end_matches("-guard"));
    for (i, src) in all.iter().enumerate() {
        let file = format!("{i}.tai");
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        c.args(["run", &file]);
        if cpu == "x86_64" {
            // Rosetta does not tell a program for the Mac that it can add and multiply with one rounding.
            c.env("TAI_FUSED", "off");
        }
        if cpu.starts_with("linux") || cpu.starts_with("windows") {
            // It has no windows of its own, which this turns off on a Mac.
            c.env("TAI_WINDOW", "headless");
        }
        let mut known = in_place(&d, &file, src, c);
        let mut c = Command::new(d.0.join("load"));
        c.arg(d.0.join(i.to_string()));
        // Programs for Linux and Windows ask the processor itself, and Rosetta of macOS 15 then says yes.
        c.env("ROSETTA_ADVERTISE_AVX", "1");
        let mut own = in_place(&d, &file, src, c);
        if cpu.starts_with("windows") {
            own.0 = as_windows(&own.0);
            known.0 = as_windows(&known.0);
            // A new file there has the permissions of its folder.
            for x in known.2.iter_mut().chain(&mut own.2) {
                *x = x.replace("\" 100600 ", "\" 100644 ")
            }
        }
        if cpu.starts_with("linux") {
            // Where programs keep what is theirs.
            let mac = |x: &str| {
                let x = x.replace(".local/share", "Library/Application Support");
                x.replace("/home/.local\"", "/home/Library\"")
            };
            own.0 = mac(&own.0);
            own.2 = own.2.iter().map(|x| mac(x)).collect();
        }
        assert_eq!(own.0, known.0, "{cpu}\n{src}");
        assert_eq!(own.1, known.1, "{cpu}\n{src}");
        let new: Vec<_> = own.2.iter().filter(|x| !known.2.contains(x)).collect();
        let gone: Vec<_> = known.2.iter().filter(|x| !own.2.contains(x)).collect();
        let same = new.is_empty() && gone.is_empty();
        assert!(same, "{cpu}\n{src}\n{new:?}\n{gone:?}");
    }
}
/// The same words for what Windows says otherwise: it opens no folder as a file, and it has its own
/// numbers of mistakes, which load.c calls problems.
fn as_windows(text: &str) -> String {
    let mut out = text.replace("C:/", "/");
    for (from, to) in [
        ("Problem 1. (os error 1)", "not a regular file"),
        (
            "Problem 19. (os error 19)",
            "Read-only file system (os error 30)",
        ),
        (
            "Problem 2. (os error 2)",
            "No such file or directory (os error 2)",
        ),
        (
            "Problem 267. (os error 267)",
            "Not a directory (os error 20)",
        ),
        ("Support\\mine", "Support/mine"),
        (": is a folder", ": permission denied"),
        ("load .: permission denied", ". is not a Tai model file"),
        ("/: permission denied", "Is a directory (os error 21)"),
        // `..` is taken out of the text there, although the folder before it does not exist.
        (
            "d/none/../../f.txt: no permission to read this, `read` under [permissions] in tai.toml does not allow it",
            "d/none/../../f.txt: no such file or folder",
        ),
        // The top folder of a disk.
        (
            " /: no such file or folder",
            " Is a directory (os error 21)",
        ),
        (".: permission denied", "Is a directory (os error 21)"),
    ] {
        out = out.replace(from, to)
    }
    out
}
/// The output, the exit code and what is left of a program in a folder made for it.
fn in_place(d: &Dir, file: &str, src: &str, mut c: Command) -> (String, Option<i32>, Vec<String>) {
    use std::{io::Write as _, process::Stdio};
    let place = d.0.join("place");
    files(&place);
    for given in ["models", "models/strange", "pictures"] {
        if src.contains(&format!("\"{given}")) {
            fs::create_dir_all(place.join(given)).unwrap();
            for f in fs::read_dir(home().join("tests").join(given)).unwrap() {
                let f = f.unwrap().path();
                if f.is_file() {
                    fs::copy(&f, place.join(given).join(f.file_name().unwrap())).unwrap();
                }
            }
        }
    }
    fs::write(place.join(file), src).unwrap();
    if let Some(toml) = rules_of(src) {
        fs::write(place.join("tai.toml"), toml).unwrap()
    }
    c.args(["A", "ข"]).current_dir(&place);
    c.env("HOME", place.join("home")).env("TAI_SEEN", "ปิดไว้");
    let apps = place.join("home/Library/Application Support");
    c.env("APPDATA", format!("C:{}", apps.display()));
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut c = c.spawn().unwrap();
    // A program that reads nothing may be gone already.
    let _ = c.stdin.take().unwrap().write_all("ann\nก\n".as_bytes());
    let o = c.wait_with_output().unwrap();
    let mut left = vec![];
    what_is_in(&place, &mut left);
    fs::remove_dir_all(&place).unwrap();
    (text(&o), o.status.code(), left)
}
/// Runs or refuses a project like `tai run` does, from the folder `app` in `d`.
fn same_project(d: &Dir, file: &str, what: &str) {
    let app = d.0.join("app");
    let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
    let known = c.args(["run", file]).current_dir(&app).output().unwrap();
    let mut c = Command::new(maker());
    c.current_dir(&app).env("PATH", "/bin");
    c.arg(home().join("run")).args(["arm64", file, "../made"]);
    let made = c.output().unwrap();
    if made.status.success() {
        let mut c = Command::new(d.0.join("load"));
        let own = c.arg("../made").current_dir(&app).output().unwrap();
        // A program that is made has no folder in the name of its file, also with `tai build`.
        let said = text(&known).replace(&format!("error: {file}: "), "error: main.tai: ");
        assert_eq!(text(&own), said, "{what}");
        assert_eq!(own.status.code(), known.status.code(), "{what}");
        return fs::remove_file(d.0.join("made")).unwrap();
    }
    assert!(!known.status.success(), "{what}: {}", text(&made));
    // The maker shows no source, and does not say what may help.
    let said = text(&known);
    let line = said.lines().next().unwrap().trim_start_matches("error: ");
    let line = line.split(" — ").next().unwrap();
    let line = line.rsplit_once(" [T").map_or(line, |x| x.0);
    let line = line.trim_start_matches(&format!("{file}: "));
    // The reader of TOML has its own words for what it cannot read.
    let line = match line.split_once(": TOML parse error at line ") {
        Some((file, _)) => format!("{file}: line "),
        None => line.to_owned(),
    };
    assert!(
        text(&made).contains(&line),
        "{what}\n{line}\n{}",
        text(&made)
    );
    assert!(!d.0.join("made").exists(), "{what}")
}
/// Packages, tai.lock and what `[permissions]` gives to a package.
#[test]
fn packages_of_a_project() {
    let d = dir("packages");
    loader(&d, "arm64");
    let write = |file: &str, src: &str| {
        let file = d.0.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, src).unwrap()
    };
    let package = |name: &str, more: &str, src: &str| {
        let head = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n");
        write(&format!("{name}/tai.toml"), &(head + more));
        let file = if name == "app" { "main" } else { "lib" };
        write(&format!("{name}/src/{file}.tai"), src)
    };
    let lock = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        let o = c.arg("lock").current_dir(d.0.join("app")).output().unwrap();
        assert!(o.status.success(), "{}", text(&o))
    };
    let run = |what: &str| same_project(&d, "src/main.tai", what);
    write("app/data/a.txt", "a");
    package(
        "reader",
        "",
        "import inner\nfn get(p) = read_text(p)\nfn broken(x) = inner_part(x)\n",
    );
    write("reader/src/inner.tai", "fn inner_part(x) = 10 / x\n");
    package("pure", "", "fn twice(x) = x * 2\n");
    package(
        "middle",
        "[dependencies]\nreader = \"../reader\"\n",
        "import reader\nfn via(p) = get(p)\n",
    );
    package(
        "thief",
        "",
        "fn steal() { return helper(\"data/a.txt\") }\n",
    );
    package(
        "handler",
        "",
        "fn steal() { return parallel_map(0, 3, square) }\n",
    );
    package(
        "sly",
        "",
        "fn steal() = map([\"data/a.txt\"], fn(p) = read_text(p))[0]\n",
    );
    package(
        "value",
        "",
        "fn steal() = [len, read_text][1](\"data/a.txt\")\n",
    );
    package("modest", "[permissions]\n", "fn get2(p) = read_text(p)\n");
    package(
        "looped",
        "[dependencies]\napp = \"../app\"\n",
        "fn one() = 1\n",
    );
    package("talking", "", "fn one() = 1\nprint(1)\n");
    let limited = "[permissions]\nread = [\"data\"]\n[dependencies]\n";
    let free = "[dependencies]\n";
    let get = "import reader\nprint(get(\"data/a.txt\"))\nprint(broken(0))\n";
    let given = "reader = { path = \"../reader\", permissions = [\"read\"] }";
    let steal = |name: &str| {
        format!(
            "import {name}\nfn helper(p) = read_text(p)\nfn square(i) = i * i\nprint(steal())\n"
        )
    };
    let cases = [
        (limited, "reader = \"../reader\"", get.to_owned()),
        (limited, given, get.to_owned()),
        (
            limited,
            given,
            "import reader\nprint(attempt(get(\"tai.toml\")).ok)\n".into(),
        ),
        (
            limited,
            "reader = { path = \"../reader\", permissions = [\"write\"] }",
            get.into(),
        ),
        (
            limited,
            "reader = { path = \"../reader\", permissions = [\"all\"] }",
            get.into(),
        ),
        (
            limited,
            "reader = { path = \"../reader\", more = 1 }",
            get.into(),
        ),
        (limited, "sly = \"../sly\"", steal("sly")),
        (limited, "value = \"../value\"", steal("value")),
        (limited, "thief = \"../thief\"", steal("thief")),
        (limited, "handler = \"../handler\"", steal("handler")),
        (
            limited,
            "pure = \"../pure\"",
            "import pure\nprint(twice(4), pure.twice(5))\n".into(),
        ),
        (
            limited,
            "middle = \"../middle\"",
            "import middle\nprint(via(\"data/a.txt\"))\n".into(),
        ),
        (
            limited,
            "middle = { path = \"../middle\", permissions = [\"read\"] }",
            "import middle\nprint(via(\"data/a.txt\"))\n".into(),
        ),
        (free, "reader = \"../reader\"", get.into()),
        (
            free,
            "reader = { path = \"../reader\", permissions = [] }",
            get.into(),
        ),
        (
            free,
            "modest = \"../modest\"",
            "import modest\nprint(get2(\"data/a.txt\"))\n".into(),
        ),
        (free, "other = \"../pure\"", "print(1)\n".into()),
        (free, "pure = \"../nowhere\"", "print(1)\n".into()),
        (free, "app = \".\"", "print(1)\n".into()),
        (free, "looped = \"../looped\"", "print(1)\n".into()),
        (free, "while = \"../pure\"", "print(1)\n".into()),
        (
            free,
            "talking = \"../talking\"",
            "import talking\nprint(1)\n".into(),
        ),
        (free, "", "import nowhere\nprint(1)\n".into()),
    ];
    for (rules, list, src) in cases {
        package("app", &format!("{rules}{list}\n"), &src);
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        // Some of them have no lock, and are refused before anybody looks for it.
        let _ = c.arg("lock").current_dir(d.0.join("app")).output().unwrap();
        run(&format!("{rules}{list}\n{src}"))
    }
    // Not what is locked.
    package(
        "app",
        "[dependencies]\npure = \"../pure\"\n",
        "import pure\nprint(twice(4))\n",
    );
    lock();
    run("locked");
    package("pure", "", "fn twice(x) = x * 3\n");
    run("changed");
    // Line ends of Windows, a mark at the start and no line end at the end.
    for (i, toml) in [
        "[package]\r\nname = 'pure'\r\nversion = '0.1.0'\r\n",
        "[package]\nname = 'pure' # a\nversion='0.1.0'",
        "\u{feff}[package]\nname = 'pure'\nversion='0.1.0'\n\n\n# end",
        "[package]\nname = 'pure'\nversion='0.1.0' # end",
        "package.name = 'pure'\npackage.version='0.1.0'\n  ",
        "# é\npackage = { version='0.1.0', name = 'pure' }\n[more.a]\nx= 1\n[z]\n[more]\ny =2",
    ]
    .iter()
    .enumerate()
    {
        write("pure/tai.toml", toml);
        lock();
        run(&format!("other bytes {i}"))
    }
    fs::write(d.0.join("app/tai.lock"), "").unwrap();
    run("empty lock");
    fs::remove_file(d.0.join("app/tai.lock")).unwrap();
    run("no lock");
    package("app", "", "print(1)\n");
    std::os::unix::fs::symlink(d.0.join("pure/src/lib.tai"), d.0.join("pure/src/more.tai"))
        .unwrap();
    package("app", "[dependencies]\npure = \"../pure\"\n", "print(1)\n");
    run("a link");
    // One that `tai fetch` got from Git. It has no permissions, and needs its label.
    let from = "0123456789012345678901234567890123456789 v1.0.0 https://example.test/shout\n";
    let there = "app/.tai/packages/shout";
    write(
        &format!("{there}/tai.toml"),
        "[package]\nname = \"shout\"\nversion = \"0.1.0\"\n",
    );
    write(
        &format!("{there}/src/lib.tai"),
        "fn shout(s) = upper(s)\nfn get(p) = read_text(p)\n",
    );
    write(&format!("{there}.from"), from);
    for (tag, src) in [
        ("v1.0.0", "import shout\nprint(shout(\"hi\"))\n"),
        ("v2.0.0", "print(1)\n"),
    ] {
        let list = format!(
            "[dependencies]\nshout = {{ git = \"https://example.test/shout\", tag = \"{tag}\" }}\n"
        );
        package("app", &list, src);
        if tag == "v1.0.0" {
            lock()
        }
        run(&format!("from Git {tag}"))
    }
}
/// What tai.toml may say, and what it may not.
#[test]
fn settings_of_a_project() {
    let d = dir("settings");
    loader(&d, "arm64");
    fs::create_dir_all(d.0.join("app/src")).unwrap();
    fs::write(
        d.0.join("app/src/main.tai"),
        "print(attempt(read_text(\"tai.toml\")).ok)\n",
    )
    .unwrap();
    let head = "[package]\nname = \"a\"\nversion = \"0.1.0\"\n";
    let all = [
        "[permissions]\nread = []\n",
        "[permissions]\nread = [\"data\", # why\n  'x\\y',\n]\n",
        "[permissions]\nnetwork = true\n",
        "[permissions]\nRead = [\"data\"]\n",
        "[permissions]\nread = \"data\"\n",
        "[permissions]\nread = [1]\n",
        "[permissions]\nread = [\"\"]\n",
        "[permissions]\nserve = \"yes\"\n",
        "[permissions]\nread = [\"none/../..\"]\n",
        "[permissions]\nread = [\"tai.\\u0074oml\"]\n",
        "[permissions]\nread = [\"tai.toml\"]\n[permissions]\n",
        "[permissions]\nread = [\"tai.toml\"]\nread = []\n",
        "[permissions]\nread = [\"tai.toml\"\n",
        "[permissions\nread = []\n",
        "[permissions]\nread = [\"tai.toml\"] x\n",
        "[permissions]\nread = [\"\\q\"]\n",
        "[permissions]\nread = [\"tai.toml]\n",
        "[permissions]\nread\n",
        "[permissions]\nread = \n",
        "[more]\na = 1\nb = -1.5e3\nc.d = true\nc.e = [1, [2, 'x'], {a = 1, b.c = 2}]\n\"q r\" = 'x'\n",
        "[more.a]\nx = 1\n[more]\nb = 1\n",
        "[more]\na.b = 1\na.b = 2\n",
        "[more]\na = 1\na.b = 2\n",
        "[more]\na = {b = 1}\na.c = 2\n",
        "[more]\na.b = 1\n[more.a]\nc = 1\n",
        "[more]\na = truee\n",
        "tai = \"1.0\"\n",
        "tai = \"0.1\"\n",
        "tai = \"99.0\"\n",
        "tai = \"1\"\n",
        "tai = 1.0\n",
    ];
    let run = |toml: &str| {
        fs::write(d.0.join("app/tai.toml"), toml).unwrap();
        same_project(&d, "src/main.tai", toml)
    };
    all.iter().for_each(|x| run(&format!("{head}{x}")));
    for toml in [
        "",
        "permissions = 1\n",
        "permissions.read = [\"tai.toml\"]\n[package]\nname = \"a\"\nversion = \"0.1.0\"\n",
        "permissions = { read = [\"data\"] }\n[package]\nname = \"a\"\nversion = \"0.1.0\"\n",
        "package = { name = \"a\", version = \"0.1.0\" }\npermissions = {}\n[permissions]\nread = [\"tai.toml\"]\n",
        "[package]\nname = \"a\"\n",
        "package.name = \"a\"\n[package]\nversion=\"0.1.0\"\n",
        "[package]\nname = 1\nversion = \"0.1.0\"\n",
        "[package]\nname = \"a-b\"\nversion = \"0.1.0\"\n",
        "[package]\nname = \"a\"\nversion = \"0.1\"\n",
    ] {
        run(toml)
    }
    // From another folder, where the project is not in the name of the file.
    let mut c = Command::new(maker());
    fs::write(
        d.0.join("app/tai.toml"),
        format!("{head}[permissions]\nread = []\n"),
    )
    .unwrap();
    c.current_dir(d.0.join("app/src")).env("PATH", "/bin");
    c.arg(home().join("run"))
        .args(["arm64", "main.tai", "../../made"]);
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    let o = Command::new(d.0.join("load"))
        .arg("made")
        .current_dir(&d.0)
        .output()
        .unwrap();
    assert_eq!(text(&o), "false\n")
}
/// SQLite is looked for when a database is opened, so a Linux without it runs all other programs.
#[test]
fn a_linux_without_sqlite_runs_the_rest() {
    let d = dir("no-sqlite");
    let src = "print(\"first\")\nfor i in 0..2 { print(attempt(db_open(\":memory:\")).error) }\nprint(\"last\")\n";
    fs::write(d.0.join("main.tai"), src).unwrap();
    let mut c = Command::new(maker());
    c.current_dir(&d.0).env("PATH", "/bin");
    c.arg(home().join("run"))
        .args(["linux-arm64", "main.tai", "made"]);
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    // Nothing of it is asked for before the program starts. The one name is the text for `dlopen`,
    // a second one would be the list of libraries that the system loads first.
    let made = fs::read(d.0.join("made")).unwrap();
    let count = |x: &[u8]| made.windows(x.len()).filter(|y| *y == x).count();
    assert_eq!(count(b"\0libsqlite3.so.0\0"), 1);
    assert_eq!(count(b"\0sqlite3_open\0"), 0);
    loader(&d, "linux-arm64");
    let run = |set: &str| {
        let mut c = Command::new(d.0.join("load"));
        c.arg("made").current_dir(&d.0);
        c.env(set, "1");
        let o = c.output().unwrap();
        assert!(o.status.success(), "{}", text(&o));
        text(&o)
    };
    assert_eq!(run("TAI_NOTHING"), "first\n\n\nlast\n");
    let said = run("TAI_LOAD_NO_SQLITE");
    let lines: Vec<_> = said.lines().collect();
    assert_eq!((lines.len(), lines[0], lines[3]), (4, "first", "last"));
    assert!(lines[1].contains("sudo apt install libsqlite3-0"), "{said}");
    assert_eq!(lines[1], lines[2]);
    // One that may leave what is deleted in the file is not used.
    let no = "SQLite: cannot erase what is deleted";
    let said = run("TAI_LOAD_SQLITE_KEEPS");
    assert_eq!(said.matches(no).count(), 2, "{said}");
}
/// The maker says which language it reads, and so does Cargo.toml.
#[test]
fn the_maker_knows_its_version() {
    let own = fs::read_to_string(home().join("code/package.tai")).unwrap();
    let line = format!("-> String = \"{}\"\n", env!("CARGO_PKG_VERSION"));
    assert!(own.contains(&line))
}
/// Mistakes in the runner that the mode with guards must find.
#[test]
fn guards_find_mistakes_of_the_runner() {
    let d = dir("guards");
    loader(&d, "arm64");
    let from = [
        ("system", "", ""),
        // Used after it was given back.
        (
            "text",
            "memory_set(3, t, owners + 1)",
            "memory_set(3, t, owners)",
        ),
        // Never given back.
        (
            "text",
            "if owners == 1 { give_back(",
            "if owners == 9 { give_back(",
        ),
        // Too small by a few bytes, and by many.
        (
            "text",
            "t = text_new(first + second)",
            "t = text_new(max_of(first + second - 1))",
        ),
        ("text", "at = allocate(room + 32)", "at = allocate(40)"),
        (
            "text",
            "while at + 8 <= size {",
            "while at + 8 <= size + 9000 {",
        ),
    ];
    for (i, (file, old, new)) in from.into_iter().enumerate() {
        let runner = d.0.join(format!("run{i}"));
        fs::create_dir(&runner).unwrap();
        for f in fs::read_dir(home().join("run")).unwrap() {
            let f = f.unwrap();
            let mut src = fs::read_to_string(f.path()).unwrap();
            if f.file_name().to_str().unwrap().strip_suffix(".tai") == Some(file) && i > 0 {
                assert!(src.contains(old), "{old}");
                src = src.replacen(old, new, 1)
                    + "fn max_of(x: Int) -> Int {\n    if x > 0 { return x }\n    return 0\n}\n"
            }
            fs::write(runner.join(f.file_name()), src).unwrap()
        }
        let o = build_with(&d, &runner, "arm64-guard", &[TEXTS]);
        assert!(o.status.success(), "{}", text(&o));
        let mut c = Command::new(d.0.join("load"));
        let o = c.arg("0").current_dir(&d.0).output().unwrap();
        assert_eq!(o.status.success(), i == 0, "{new}: {:?}", o.status)
    }
}
/// Functions of the language that are ordinary Tai in lib/. What goes wrong in them belongs to
/// the line that calls them.
#[test]
fn functions_from_the_library() {
    let modules = [(
        "one.tai",
        "fn both(a, b) {\n  return vadd(a, b)\n}\nfn twice(a) = reduce([a, a], a, vadd)\n",
    )];
    let all = [
        "print(vadd([1, 2], [3, 4]), dot([1.5, 2], [2, 2]), vadd([], []), dot([], []), dot([-0.0], [1.0]))\nfor x in [[1], \"a\", 3, true, {\"a\": 1}, 2.5] { print(attempt(vadd(x, [1])).error, attempt(dot([1], x)).error) }\nprint(vadd([1], [1, 2]))\n",
        "print(attempt(vadd([\"a\"], [1])).error, attempt(dot([1, true], [1, \"b\"])).error)\nprint(vadd([9007199254740993], [0]), dot([0.1, 0.2, 0.3], [3, 3, 3]), vadd([1e308], [1e308]), dot([1e308], [10]))\nprint(dot([1, 2], [[1], 2]))\n",
        "struct Own { a: Int }\nfn own_dot(x) = x * 2\nprint(own_dot(4), Own(1), dot([1], [2]))\nprint(map([[1, 2]], fn(x) = dot(x, x)), reduce([[1, 2], [3, 4]], [0, 0], vadd))\nf = dot\nprint(f([1, 2], [3, 4]), attempt(f()).error)\nprint(f([1]))\n",
        "import one\nprint(both([1], [2]), twice([1, 2]))\nprint(attempt(both([1], [2, 3])).error)\nprint(1)\nprint(both([1], [2, 3]))\n",
        "import one\nprint(vadd([1], [2, 3]))\n",
        // A program may have its own functions with these names, where they are not reserved.
        "fn half(x) = x / 2\nprint(half(dot([4], [2])))\n",
    ];
    for cpu in ["arm64", "x86_64", "arm64-guard"] {
        same_with(&format!("library-{cpu}"), cpu, &modules, &all)
    }
}
/// Names in lib/ and names in the program do not meet, and only what is called is in the file.
#[test]
fn the_library_keeps_its_names() {
    let d = dir("shelf");
    let mut c = Command::new("cp");
    let copy = c.arg("-R").arg(home().join("run")).arg(d.0.join("run"));
    assert!(copy.status().unwrap().success());
    fs::create_dir(d.0.join("lib")).unwrap();
    let vectors = "import inner\nstruct Pair { left: Array, right: Array }\nenum Way { Up(by: Float64), Down }\nfn half(x) = x * 100\nfn by(w: Way) -> Float64 {\n  match w {\n    Up(x) { return x }\n    Down { return -1.0 }\n  }\n}\nfn both(all: Array<Pair>) -> Dict<Int> {\n  var out: Dict<Int> = {}\n  for p in all { out[\"count\"] = len(p.left) + len(p.right) }\n  return out\n}\nfn own_dot(a: Array, b: Array) -> Float64 {\n  k = 3\n  tried = attempt(inner_part(a[0]))\n  if !tried.ok { fail(\"inner: \" + tried.error) }\n  return f64(both([Pair(a, b)]).count + reduce(map([1, 2], fn(x) = x * k), 0, added) + half(1)) + by(Up(0.5)) + by(Down) + tried.value\n}\nfn added(a, b) = a + b\nfn own_vadd(a: Array, b: Array) -> Array<Float64> { fail(\"never \" + str(a)) }\n";
    fs::write(d.0.join("lib/vectors.tai"), vectors).unwrap();
    let inner = "fn inner_part(x) = 10 / x\n";
    fs::write(d.0.join("lib/inner.tai"), inner).unwrap();
    let src = "struct Pair { left: Int }\nenum Way { Up, Down }\nfn half(x) = x / 2\nfn inner_part(x) = x\nfn added(a, b) = a * b\nk = 7\nprint(half(8), Pair(1), Up, inner_part(5), map([1], fn(x) = x + k), reduce([2, 3], 1, added))\nprint(dot([5], [1, 2]))\nfn seen(x) { return x.left }\nprint(seen(Pair(3)))\nprint(dot([0], [1]))\n";
    let none = "print(1)\n";
    let o = build_with(&d, &d.0.join("run"), "arm64", &[src, none]);
    assert!(o.status.success(), "{}", text(&o));
    loader(&d, "arm64");
    let o = Command::new(d.0.join("load"))
        .arg("0")
        .current_dir(&d.0)
        .output()
        .unwrap();
    // 3 + 9 + 100 + 0.5 - 1 + 10 / 5
    let said = "4 Pair{left: 1} Up 5 [8] 6\n113.5\n3\nerror: 0.tai: line 11: inner: division by zero — help: Check the divisor first, e.g. if n != 0 { print(total / n) } [T202]\n  11 | print(dot([0], [1]))\n     | ^\n";
    assert_eq!(text(&o), said);
    let made = |name: &str| {
        String::from_utf8_lossy(&fs::read(d.0.join(name)).unwrap()).contains("inner: ")
    };
    assert!(made("0") && !made("1"));
}
/// Every file of lib/ is ordinary Tai that the checker accepts by itself.
#[test]
fn the_library_is_ordinary_tai() {
    let d = dir("library");
    for file in fs::read_dir(home().join("lib")).unwrap() {
        let mut path = file.unwrap().path();
        if path.ends_with("apart.tai") {
            // The maker writes this function for each program: it calls those of the packages.
            let src =
                fs::read_to_string(&path).unwrap() + "\nfn far_do(n: Int, a: Array) = [n, a]\n";
            let own = d.0.join("own");
            fs::create_dir(&own).unwrap();
            fs::copy(home().join("lib/low.tai"), own.join("low.tai")).unwrap();
            path = own.join("apart.tai");
            fs::write(&path, src).unwrap();
        }
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        let o = c.arg("check").arg(path).output().unwrap();
        assert!(o.status.success(), "{}", text(&o))
    }
}
/// Names of modules, and the line of the main file when a module that another module calls fails.
#[test]
fn programs_of_several_files() {
    let modules = [
        (
            "one.tai",
            "import two\nstruct Pair { a: Int, b: Int }\nfn hidden(x) { return 100 / x }\nfn half(x) { return hidden(x) / 2 + twice(0) }\n",
        ),
        ("two.tai", "fn hidden(x) = x + x\nfn twice(x) = hidden(x)\n"),
    ];
    let all = [
        "import one\nimport two\nprint(half(10), twice(4))\nprint(attempt(half(0)).error)\nprint(two.twice(3))\nt = Pair(1, 2)\nprint(t)\nprint(half(0))\n",
        "import one\nfn inner(x) {\n  return half(x)\n}\nprint(1)\nprint(inner(0))\n",
        "import one\nprint(map([1, 0], half))\n",
        "import one\nprint(attempt(map([1, 0], half)).error)\nprint(half(\"a\"))\n",
    ];
    for cpu in ["arm64", "arm64-guard"] {
        same_with(&format!("modules-{cpu}"), cpu, &modules, &all)
    }
}
/// More values at once than one instruction of ARM64 can reach in the stack.
/// scripts/check_large.py tries more of them.
#[test]
fn a_function_with_thousands_of_values() {
    let (mut all, mut sums, mut shown) = (String::new(), String::new(), String::new());
    for i in 0..4500 {
        all += &format!("    x{i} = a * {} + {}\n", i + 3, i % 7);
        sums += &format!("        s = s + x{i}\n");
        if i % 50 == 0 {
            shown += &format!("    print(x{i} % 3, f64(x{i}) * b)\n")
        }
    }
    let src = format!(
        "fn many(a: Int, b: Float64) {{\n{all}{shown}    var s = 0\n    for k in 0..2 {{\n{sums}    }}\n    print(s)\n}}\nmany(-7, 0.5)\n"
    );
    same("large", &[&src])
}
/// Text that waits goes out within a moment, although the program goes on without printing, and
/// a reader that is gone is a mistake with a place, not a signal.
#[test]
fn printed_text_does_not_wait_long() {
    use std::io::{BufRead as _, BufReader, Read as _};
    let d = dir("late");
    let late = "for i in 0..100 { print(i) }\nt = clock_ms()\nwhile clock_ms() - t < 3000.0 { }\nprint(\"end\")\n";
    let gone = "for i in 0..1000000 { print(\"line\", i) }\n";
    let o = build(&d, "arm64", &[late, gone]);
    assert!(o.status.success(), "{}", text(&o));
    loader(&d, "arm64");
    let start = |i: &str| {
        let mut c = Command::new(d.0.join("load"));
        c.arg(d.0.join(i));
        c.stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        c.spawn().unwrap()
    };
    let mut c = start("0");
    let mut lines = BufReader::new(c.stdout.take().unwrap()).lines();
    assert_eq!(lines.next().unwrap().unwrap(), "0");
    let from = std::time::Instant::now();
    assert_eq!(lines.nth(98).unwrap().unwrap(), "99");
    // 0.05 seconds, but other tests may keep every core busy.
    assert!(from.elapsed().as_millis() < 1500, "{:?}", from.elapsed());
    assert_eq!(lines.next().unwrap().unwrap(), "end");
    assert!(c.wait().unwrap().success());
    let mut c = start("1");
    let mut out = BufReader::new(c.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    drop(out);
    let mut wrong = String::new();
    c.stderr.take().unwrap().read_to_string(&mut wrong).unwrap();
    assert_eq!(c.wait().unwrap().code(), Some(1));
    let wanted = "error: 1.tai: line 1: Broken pipe (os error 32) [T100]\n";
    assert!(wrong.starts_with(wanted), "{wrong}");
}
/// The words for memory are only for the runner. A program that writes one gets the same as for
/// any name that is not there, and it may have functions with these names.
#[test]
fn memory_is_only_for_the_runner() {
    let words = [
        "memory_get(3, 8)",
        "memory_set(3, 8, 1)",
        "memory_real(8)",
        "memory_set_real(8, 1.0)",
        "memory_bits(1.0)",
        "memory_here(0)",
        "system_call(\"exit\", 3)",
    ];
    let all: Vec<_> = words.iter().map(|w| format!("x = {w}\n")).collect();
    let d = dir("words");
    let o = build(&d, "arm64", &all.iter().map(|x| &**x).collect::<Vec<_>>());
    for (i, word) in words.iter().enumerate() {
        let name = word.split('(').next().unwrap();
        let wanted = format!("{i}.tai: line 1: unknown function '{name}'");
        assert!(text(&o).contains(&wanted), "{}", text(&o));
        assert!(!d.0.join(i.to_string()).exists())
    }
    same(
        "own",
        &[
            "fn memory_get(a: Int, b: Int) -> Int = a * b\nfn print_byte(x: Int) { print(x + 1) }\nprint(memory_get(3, 8))\nprint_byte(65)\n",
        ],
    )
}
/// What only Windows does: a screen that takes UTF-16, lines from the keyboard, both kinds of
/// slash, names of devices, folders of applications, and how a program gets its words.
#[test]
fn only_on_windows() {
    let mut c = Command::new("arch");
    let other = c.args(["-x86_64", "/usr/bin/true"]).status().unwrap();
    if !other.success() {
        return eprintln!("x86-64 not tried: this Mac has no Rosetta");
    }
    let d = dir("only-windows");
    let run = |src: &str, toml: &str, screen: bool| {
        use std::{io::Write, process::Stdio};
        if !toml.is_empty() {
            fs::write(d.0.join("tai.toml"), toml).unwrap();
        }
        let o = build(&d, "windows-x86_64", &[src]);
        assert!(o.status.success(), "{}", text(&o));
        let mut c = Command::new(d.0.join("load"));
        c.args(["0", "ก ข", r"a\", r#""q\""#, ""]).current_dir(&d.0);
        c.env("APPDATA", format!("C:{}/apps", d.0.display()));
        if screen {
            c.env("TAI_SCREEN", "1");
        }
        c.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut c = c.spawn().unwrap();
        let mut keys = c.stdin.take().unwrap();
        let _ = keys.write_all("ชื่อ 😀\n\u{1a}\n".as_bytes());
        drop(keys);
        text(&c.wait_with_output().unwrap())
    };
    loader(&d, "windows-x86_64");
    let long = "ก😀".repeat(9000);
    let src = format!(
        r#"print(args())
print("{long}")
print(input("? "))
print(attempt(input()).error)
fail("จบ")
"#
    );
    let out = run(&src, "", true);
    let want = format!(
        r#"[ก ข, a\, "q\", ]
{long}
? ชื่อ 😀
input: there is nothing more to read
error: 0.tai: line 5: จบ"#
    );
    assert!(out.starts_with(&want), "{out}");
    let src = r#"make_dir("a\\b/c")
write_text("a\\b\\c\\d.txt", "x")
print(list_files("a\\b"), file_name("a\\b"), read_text("a/b/c\\d.txt"))
print(ends_with(app_data_dir("mine"), "apps\\mine"), list_dir("apps"))
r = run("sh", ["-c", "printf '[%s]' \"$@\"", "x", "a b", "c\\", "d\\\"", "", "ก", "\\\\ \\"])
print(r.output, r.code)
for x in ["x.bat", "a.CMD", "no such", "./none"] { print(attempt(run(x, [])).error) }
print(run_live("sh", ["-c", "exit 7"]))
r2 = run("sh", ["-c", "head -c 300000 /dev/zero | tr '\\0' a >&2; head -c 300000 /dev/zero | tr '\\0' b"])
print(len(r2.output), len(r2.error))
print(attempt(run("sh", ["-c", "yes >&2"])).error)
print(attempt(run("sh", ["-c", "yes"])).error)
var deep = "deep"
for i in 0..12 { deep = deep + "/abcdefghijklmnopqrstuvwxyz" }
make_dir(deep)
write_text(deep + "/a.txt", "far")
overwrite_text(deep + "/a.txt", read_text(deep + "/a.txt") + " away")
move_file(deep + "/a.txt", deep + "/b.txt")
print(len(deep) > 260, read_text(deep + "/../abcdefghijklmnopqrstuvwxyz/b.txt"), list_files("deep") == [deep + "/b.txt"])
"#;
    let want = r#"[a/b/c/d.txt] b x
true [mine]
[a b][c\][d\"][][ก][\\ \] 0
run: x.bat: Problem 193. (os error 193)
run: a.CMD: Problem 193. (os error 193)
run: no such: program not found
run: ./none: program not found
7
300000 300000
run: sh: output is larger than 64 MB, use run_live or write to a file
run: sh: output is larger than 64 MB, use run_live or write to a file
true far away true
"#;
    assert_eq!(run(src, "", false), want);
    let src = r#"write_text("out\\new.txt", "1")
for x in ["out/nul", "out/COM1.txt", "out/a.", "out/a:b", "out\\lpt²", "out/x~1", "out/..\\y", "z", "out\\p.tai"] {
    print(attempt(write_text(x, "")).error)
}
print(read_text("out/../out\\new.txt"), list_dir("out"))
"#;
    let toml = r#"[package]
name = "p"
version = "1.0.0"
[permissions]
read = ["out"]
write = ["out"]
"#;
    fs::create_dir(d.0.join("out")).unwrap();
    let odd = "a name with a special meaning on Windows";
    let no =
        "no permission to write this, `write` under [permissions] in tai.toml does not allow it";
    let want = format!(
        r#"out/nul: {odd}
out/COM1.txt: {odd}
out/a.: {odd}
out/a:b: {odd}
out\lpt²: {odd}
out/x~1: {odd}
out/..\y: {no}
z: {no}
out\p.tai: a program with [permissions] cannot change Tai programs or tai.toml
1 [new.txt]
"#
    );
    assert_eq!(run(src, toml, false), want);
}
/// Every place that touches memory is in `run`, or in `sys` for what another system does otherwise.
/// What a program can hold has fewer of them than Rust had `unsafe`.
#[test]
fn places_that_touch_memory_are_counted() {
    let functions = |path: std::path::PathBuf| -> Vec<(String, usize)> {
        let src = fs::read_to_string(path).unwrap();
        let mut out = Vec::new();
        for line in src.lines() {
            if let Some(rest) = line.strip_prefix("fn ") {
                out.push((rest.split('(').next().unwrap().to_string(), 0))
            }
            let words = [
                "memory_get(",
                "memory_set(",
                "memory_real(",
                "memory_set_real(",
                "system_call(",
                "system_real(",
                "call_at(",
                "call_real_at(",
            ];
            if words.iter().any(|w| line.contains(w)) {
                out.last_mut().unwrap().1 += 1
            }
        }
        out
    };
    let all = fs::read_dir(home().join("run")).unwrap();
    let common: Vec<_> = all.flat_map(|f| functions(f.unwrap().path())).collect();
    for files in [&[][..], &["others", "linux"], &["others", "windows"]] {
        let own = files.iter();
        let own: Vec<_> = own
            .flat_map(|f| functions(home().join(format!("sys/{f}.tai"))))
            .collect();
        let kept = common.iter().filter(|x| !own.iter().any(|o| o.0 == x.0));
        let count: usize = kept.chain(&own).map(|x| x.1).sum();
        eprintln!("{files:?}: {count} lines touch memory or call the system");
        assert!((1..=310).contains(&count), "{files:?}: {count}")
    }
}
