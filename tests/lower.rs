// code/lower.tai, code/program.tai and the folder `run`: programs with no Rust inside. They must do
// what `tai run` does, down to the text and the line of a mistake.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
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
    c.args(["-w", "-O1", "-arch", cpu, "-o", "load"])
        .arg(home().join("tests/load.c"));
    let o = c.current_dir(&d.0).output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
}
/// Every CPU this Mac can run, and the mode with guards, at the same time.
fn same(name: &str, all: &[&str]) {
    let mut c = Command::new("arch");
    let other = c.args(["-x86_64", "/usr/bin/true"]).status();
    let mut cpus = vec!["arm64", "arm64-guard"];
    match other.unwrap().success() {
        true => cpus.push("x86_64"),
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
/// What `[permissions]` says in tai.toml, if the first line gives it, and the same as JSON.
fn rules_of(src: &str) -> Option<(String, String)> {
    let (rules, _) = src.strip_prefix("//rules ")?.split_once('\n').unwrap();
    let mut toml = String::from("[package]\nname = \"a\"\nversion = \"0.1.0\"\n[permissions]\n");
    let json = ["read", "write", "run", "app_data", "secrets"].map(|key| {
        let found = rules.split_once(&format!("\"{key}\": "));
        let list = found.map_or("[]", |(_, x)| &x[..=x.find(']').unwrap()]);
        toml += &format!("{key} = {list}\n");
        format!("\"{key}\": {list}")
    });
    Some((toml, format!("{{{}}}", json.join(", "))))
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
        for cpu in ["arm64", "arm64-guard"] {
            for (part, all) in all.chunks(all.len().div_ceil(3)).enumerate() {
                s.spawn(move || same_with_files(&format!("files-{cpu}-{part}"), cpu, all));
            }
        }
    })
}
fn same_with_files(name: &str, cpu: &str, all: &[&str]) {
    let d = dir(name);
    for (i, src) in all.iter().enumerate() {
        if let Some((_, json)) = rules_of(src) {
            fs::write(d.0.join(format!("{i}.tai.rules")), json).unwrap()
        }
    }
    let o = build(&d, cpu, all);
    assert!(o.status.success(), "{}", text(&o));
    loader(&d, "arm64");
    for (i, src) in all.iter().enumerate() {
        let file = format!("{i}.tai");
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        c.args(["run", &file]);
        let known = in_place(&d, &file, src, c);
        let mut c = Command::new(d.0.join("load"));
        c.arg(d.0.join(i.to_string()));
        let own = in_place(&d, &file, src, c);
        assert_eq!(own.0, known.0, "{cpu}\n{src}");
        assert_eq!(own.1, known.1, "{cpu}\n{src}");
        let new: Vec<_> = own.2.iter().filter(|x| !known.2.contains(x)).collect();
        let gone: Vec<_> = known.2.iter().filter(|x| !own.2.contains(x)).collect();
        let same = new.is_empty() && gone.is_empty();
        assert!(same, "{cpu}\n{src}\n{new:?}\n{gone:?}");
    }
}
/// The output, the exit code and what is left of a program in a folder made for it.
fn in_place(d: &Dir, file: &str, src: &str, mut c: Command) -> (String, Option<i32>, Vec<String>) {
    use std::{io::Write as _, process::Stdio};
    let place = d.0.join("place");
    files(&place);
    fs::write(place.join(file), src).unwrap();
    if let Some((toml, _)) = rules_of(src) {
        fs::write(place.join("tai.toml"), toml).unwrap()
    }
    c.args(["A", "ข"]).current_dir(&place);
    c.env("HOME", place.join("home")).env("TAI_SEEN", "ปิดไว้");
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
/// A program with `[permissions]` never becomes one without limits by mistake.
#[test]
fn limits_are_not_forgotten() {
    let d = dir("limits");
    fs::create_dir(d.0.join("app")).unwrap();
    fs::write(d.0.join("app/tai.toml"), "[permissions]\nread = []\n").unwrap();
    fs::write(d.0.join("app/a.tai"), "print(1)\n").unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
    c.current_dir(&d.0).env("TAI_JIT", "off");
    c.args(["run", "tool.tai"]).arg(home().join("run"));
    let o = c.args(["arm64", "app/a.tai", "made"]).output().unwrap();
    let said = text(&o);
    assert!(said.contains("has [permissions] in tai.toml"), "{said}");
    assert!(!o.status.success() && !d.0.join("made").exists());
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
/// A program that needs more than there is gets a reason and no file.
#[test]
fn what_does_not_work_yet_is_said() {
    let d = dir("refused");
    let o = build(&d, "arm64", &["x = 1\nprint(tensor([1.0, 2.0]))\n"]);
    assert_eq!(o.status.code(), Some(1));
    let wanted =
        "0.tai: line 2: tensor of Array<Float64> does not work in the runner written in Tai yet";
    assert!(text(&o).contains(wanted), "{}", text(&o));
    assert!(!d.0.join("0").exists());
    // A function given by name to something of the language that is not there yet.
    let o = build(
        &d,
        "arm64",
        &["fn api(req: Dict) -> Dict { return json_response(200, req) }\nserve(8080, api)\n"],
    );
    assert_eq!(o.status.code(), Some(1));
    assert!(
        text(&o).contains("line 2: the function that takes api does not work in the runner"),
        "{}",
        text(&o)
    )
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
/// Every place that touches memory is in `run`, and there are fewer than Rust had `unsafe`.
#[test]
fn places_that_touch_memory_are_counted() {
    let mut count = 0;
    for f in fs::read_dir(home().join("run")).unwrap() {
        let src = fs::read_to_string(f.unwrap().path()).unwrap();
        count += src
            .lines()
            .filter(|x| {
                [
                    "memory_get(",
                    "memory_set(",
                    "memory_real(",
                    "memory_set_real(",
                    "system_call(",
                    "system_real(",
                ]
                .iter()
                .any(|w| x.contains(w))
            })
            .count()
    }
    eprintln!("{count} lines touch memory or call the system");
    assert!((1..=310).contains(&count), "{count}")
}
