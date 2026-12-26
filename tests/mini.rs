// examples/mini.tai: a small compiler in Tai that writes programs for a Mac byte by byte.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn dir(name: &str) -> Dir {
    let path = std::env::temp_dir().join(format!("tai-mini-{}-{name}", std::process::id()));
    fs::create_dir(&path).unwrap();
    Dir(path)
}
fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}
/// Only `chmod` is in this PATH: no compiler, assembler, linker or codesign.
fn compile(program: &str, first: &[&str], mode: &str, from: &str, to: &str) -> Output {
    let mut c = Command::new(program);
    c.args(first).args([from, to]).env("PATH", "/bin");
    match mode {
        "" => c.env_remove("TAI_JIT"),
        mode => c.env("TAI_JIT", mode),
    };
    c.output().unwrap()
}
const TAI: &str = env!("CARGO_BIN_EXE_tai");

#[test]
fn programs_do_the_same_as_with_tai_run() {
    let d = dir("same");
    assert!(!std::path::Path::new("/bin/cc").exists());
    let numbers = "print(0)\nprint(-1)\nprint(1234567890123)\nvar low = -9223372036854775807\nlow = low - 1\nprint(low)\nprint(65536)\nprint(-7 / 2)\nprint(-7 % 3)\nprint(7 % -3)\nprint(9223372036854775807)\nprint((2 + 3) * -4 - 10 / 3)\nprint(2 - 3 - 4)\nprint(100 / 10 / 5)\n";
    let flow = "fn sign(x) {\n    if x < 0 { return -1 } else { if x == 0 { return 0 } }\n    return 1\n}\nfn eight(a, b, c, d, e, f, g, h) { return a - b + c - d + e - f + g * h }\nfn choose(x) {\n    var out = 0\n    if x != 3 { out += 1 }\n    if x <= 3 { out += 10 }\n    if x >= 3 { out += 100 }\n    if x > 3 { out += 1000 }\n    return out\n}\nprint(sign(-5))\nprint(sign(0))\nprint(sign(9))\nprint(eight(1, 2, 3, 4, 5, 6, 7, eight(8, 7, 6, 5, 4, 3, 2, 1)))\nvar i = 2\nwhile i < 5 {\n    print(choose(i)) // a note\n    var j = 0\n    while j < i { j += 1 }\n    print(j)\n    i += 1\n}\n";
    let sample = fs::read_to_string("examples/mini_sample.tai").unwrap();
    let all = [
        ("numbers", numbers.to_owned(), ""),
        ("flow", flow.to_owned(), ""),
        ("sample", sample, "integer overflow"),
        (
            "times",
            "print(1)\nvar x = 4611686018427387904\nprint(x * 2)\n".into(),
            "integer overflow",
        ),
        (
            "minus",
            "var x = -9223372036854775807\nprint(x - 1)\nprint(x - 2)\n".into(),
            "integer overflow",
        ),
        (
            "lowest",
            "var x = -9223372036854775807\nx = x - 1\nvar y = -1\nprint(x / y)\n".into(),
            "integer overflow",
        ),
        (
            "zero",
            "var x = 0\nprint(5)\nprint(5 % x)\n".into(),
            "division by zero",
        ),
    ];
    let one = |(name, src, error): &(&str, String, &str)| {
        let from = d.0.join(format!("{name}.tai"));
        let to = d.0.join(name);
        fs::write(&from, src).unwrap();
        let (from, to) = (from.to_str().unwrap(), to.to_str().unwrap());
        let o = compile(TAI, &["run", "examples/mini.tai"], "", from, to);
        assert!(o.status.success(), "{name}: {}", text(&o));
        let wanted = Command::new(TAI).args(["run", from]).output().unwrap();
        let made = Command::new(to).output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&made.stdout),
            String::from_utf8_lossy(&wanted.stdout),
            "{name}"
        );
        assert_eq!(made.status.code(), wanted.status.code(), "{name}");
        for o in [&made, &wanted] {
            assert!(text(o).contains(error), "{name}: {}", text(o));
        }
        let o = Command::new("codesign")
            .args(["--verify", "--strict", to])
            .output();
        assert!(o.unwrap().status.success(), "{name}");
    };
    std::thread::scope(|s| {
        for some in all.chunks(3) {
            s.spawn(move || some.iter().for_each(one));
        }
    });
}
#[test]
fn every_way_to_run_it_writes_the_same_bytes() {
    let d = dir("bytes");
    let at = |name: &str| d.0.join(name).to_str().unwrap().to_owned();
    let o = Command::new(TAI)
        .args(["build", "examples/mini.tai", "-o", &at("compiler")])
        .output();
    assert!(o.unwrap().status.success());
    let mut all = vec![];
    for (how, mode) in [
        ("run", ""),
        ("run", "off"),
        ("run", "always"),
        ("built", ""),
    ] {
        fs::create_dir(at(&format!("{how}{mode}"))).unwrap();
        // The name of the program is a part of its signature.
        let to = at(&format!("{how}{mode}/out"));
        let sample = "examples/mini_sample.tai";
        let o = match how {
            "run" => compile(TAI, &["run", "examples/mini.tai"], mode, sample, &to),
            _ => compile(&at("compiler"), &[], mode, sample, &to),
        };
        assert!(o.status.success(), "{how} {mode}: {}", text(&o));
        all.push(fs::read(to).unwrap())
    }
    assert!(all.iter().all(|x| *x == all[0]));
}
#[test]
fn what_it_cannot_do_is_said() {
    let d = dir("said");
    for (i, (src, why)) in [
        ("print(x)\n", "unknown variable x"),
        (
            "print(f(1))\n",
            "unknown function f with this many values: 1",
        ),
        (
            "fn f(a) { return a }\nprint(f(1, 2))\n",
            "unknown function f",
        ),
        ("print(1 < 2)\n", "only works in if and while"),
        ("if 1 { print(1) }\n", "expected a comparison"),
        ("while 1 < 2 { print(1)\n", "expected }"),
        ("print(\"a\")\n", "expected ("),
    ]
    .into_iter()
    .enumerate()
    {
        let from = d.0.join(format!("{i}.tai"));
        let to = d.0.join(format!("{i}.out"));
        fs::write(&from, src).unwrap();
        let (from, to) = (from.to_str().unwrap(), to.to_str().unwrap());
        let o = compile(TAI, &["run", "examples/mini.tai"], "", from, to);
        assert!(
            !o.status.success() && text(&o).contains(why),
            "{src}: {}",
            text(&o)
        );
        assert!(!std::path::Path::new(to).exists());
    }
}
