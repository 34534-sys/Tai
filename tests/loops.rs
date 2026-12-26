// Number loops made at random must end the same way in every mode, also when the values
// are not of the kind that the fast code was made for.
use std::{fmt::Write, fs, path::PathBuf, process::Command};

const CASES: usize = 90;
/// Arguments for (xs, ys, a, b): kinds that fit, kinds that do not, and bounds to cross.
const ARGUMENTS: &[[&str; 4]] = &[
    ["ints", "more", "3", "7"],
    ["floats", "reals", "0.5", "-2.5"],
    ["ints", "floats", "2", "1.5"],
    ["floats", "ints", "1.5", "2"],
    ["mixed", "ints", "3", "7"],
    ["[]", "floats", "1", "0.0"],
    ["ints", "short", "9223372036854775000", "5"],
];
const HELPERS: &str = r#"fn mix(p, q) {
    if p > q { return p - q }
    return p + q * 2
}
fn pick(list, i) = list[i % 7]
fn small(x) = x < 5 || x == 11
fn far(list, i) { return pick(list, i) + len(list) }
fn below(n: Int, k: Int) {
    if n > 0 { return below(n - 1, k) }
    return deep(k)
}
fn deep(k) {
    list = [1, 2, 3, 4, 5, 6, 7]
    var t = 0
    for i in 0..60 { t += mix(i, k) + pick(list, i) }
    return t
}
fn gcd(p, q) {
    if q == 0 { return p }
    return gcd(q, p % q)
}
fn power(base: Float64, k: Int) -> Float64 {
    if k <= 0 { return 1.0 }
    half = power(base, k / 2)
    if k % 2 == 0 { return half * half }
    return half * half * base
}
fn odd(k: Int) -> Bool {
    if k <= 0 { return false }
    return even(k - 1)
}
fn even(k: Int) -> Bool = !odd(k)
fn factors(k: Int) {
    var left = k
    var found = 0
    for d in 2..100 {
        while left > 0 && left % d == 0 {
            left = left / d
            found += 1
        }
        if left == 1 { return found }
    }
    return found
}
"#;
/// What the compiler knows about the numbers in a case.
#[derive(Clone, Copy, PartialEq)]
enum Known {
    Nothing,
    Ints,
    Floats,
}
struct Random(u64, Known, Vec<String>);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
    fn of<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }
    /// Mostly whole numbers, so that positions in a list are possible.
    fn whole(&mut self, depth: usize) -> String {
        // The counters of the loops around.
        if !self.2.is_empty() && self.below(4) == 0 {
            let which = self.below(self.2.len());
            return self.2[which].clone();
        }
        match self.below(if depth == 0 { 4 } else { 8 }) {
            0 => "i".into(),
            1 => "n".into(),
            2 => self.below(9).to_string(),
            3 => self.of(&["len(xs)", "len(ys)", "m"]).into(),
            4 | 5 => {
                let op = self.of(&["+", "-", "*", "%", "/"]);
                format!("({} {op} {})", self.whole(depth - 1), self.whole(depth - 1))
            }
            _ => format!("({} % 6 + 1)", self.whole(depth - 1)),
        }
    }
    fn number(&mut self, depth: usize) -> String {
        let choice = self.below(if depth == 0 { 6 } else { 19 });
        match choice {
            4 | 9 if self.1 == Known::Ints => self.whole(1),
            0 | 1 => self.whole(depth.min(1)),
            2 => self.of(&["a", "b"]).into(),
            3 => self.of(&["t", "s", "u"]).into(),
            4 => self.of(&["0.25", "1.5", "3.0"]).into(),
            5 => format!("{}[i % 5]", self.of(&["xs", "ys", "zs"])),
            6..=8 => {
                let op = self.of(&["+", "-", "*", "+", "-", "/", "%"]);
                format!(
                    "({} {op} {})",
                    self.number(depth - 1),
                    self.number(depth - 1)
                )
            }
            9 => {
                let f = self.of(&["f64", "sqrt", "abs", "sin", "cos", "exp", "log"]);
                format!("{f}({})", self.number(depth - 1))
            }
            10 => format!(
                "{}[{}]",
                self.of(&["xs", "ys", "zs"]),
                self.whole(depth - 1)
            ),
            11 => format!(
                "mix({}, {})",
                self.number(depth - 1),
                self.number(depth - 1)
            ),
            12 => format!("pick({}, i)", self.of(&["xs", "ys"])),
            13 => format!("far({}, i)", self.of(&["xs", "ys"])),
            14 if self.1 == Known::Ints => format!("int({} * 0.75)", self.whole(1)),
            14 => format!("pow({}, 0.5)", self.number(depth - 1)),
            15 => {
                let f = self.of(&["int", "round"]);
                format!("{f}({})", self.number(depth - 1))
            }
            16 => format!("gcd({}, {})", self.whole(0), self.whole(1)),
            17 if self.1 != Known::Ints => format!("power(1.5, {} % 9)", self.whole(0)),
            17 | 18 => format!("factors({} % 700)", self.whole(1)),
            _ => format!("(0 - {})", self.number(depth - 1)),
        }
    }
    /// A number for a variable that already has a type.
    fn value(&mut self, depth: usize) -> String {
        let x = self.number(depth);
        match self.1 {
            Known::Floats => format!("f64({x})"),
            _ => x,
        }
    }
    fn test(&mut self, depth: usize) -> String {
        match self.below(if depth == 0 { 3 } else { 9 }) {
            0..=2 => {
                let op = self.of(&["<", "<=", ">", ">=", "==", "!="]);
                format!("{} {op} {}", self.number(1), self.number(1))
            }
            3 => format!("({}) && ({})", self.test(depth - 1), self.test(depth - 1)),
            4 => format!("({}) || ({})", self.test(depth - 1), self.test(depth - 1)),
            5 => format!("!({})", self.test(depth - 1)),
            6 => self.of(&["flag", "!flag", "flag == true"]).into(),
            7 => format!("odd({} % 20)", self.whole(1)),
            _ => format!("small({})", self.number(1)),
        }
    }
    fn body(&mut self, depth: usize, pad: &str) -> String {
        let mut code = String::new();
        for _ in 0..1 + self.below(3) {
            let line = match self.below(if depth == 0 { 7 } else { 14 }) {
                0..=2 => {
                    let (n, op) = (self.of(&["t", "s"]), self.of(&["+=", "=", "-=", "+="]));
                    format!("{n} {op} {}", self.value(2))
                }
                3 => format!("m += {}", self.whole(1)),
                4 => format!("zs = set_at(zs, {} % 5, {})", self.whole(1), self.value(1)),
                5 => format!("n = ({}) % 1000", self.whole(2)),
                6 => format!("flag = {}", self.test(1)),
                7..=9 => {
                    let inner = self.body(depth - 1, &format!("{pad}    "));
                    let mut code = format!("if {} {{\n{inner}{pad}}}", self.test(1));
                    if self.below(2) == 0 {
                        let inner = self.body(depth - 1, &format!("{pad}    "));
                        write!(code, " else {{\n{inner}{pad}}}").unwrap()
                    }
                    code
                }
                10 => format!("if {} {{ return t }}", self.test(1)),
                11 | 12 => {
                    let name = format!("j{}", self.2.len());
                    let head = match self.below(4) {
                        0 => {
                            // Its own counter, or a loop inside could keep it running.
                            format!("while c{depth} < {} && {}", self.below(6), self.test(0))
                        }
                        1 => format!("for {name} in [2, 0, 1]"),
                        _ => format!("for {name} in 0..{} % 7", self.whole(1)),
                    };
                    let own = head.starts_with("for");
                    if own {
                        self.2.push(name)
                    }
                    let inner = self.body(depth - 1, &format!("{pad}    "));
                    if own {
                        self.2.pop();
                    }
                    let (start, step) = match own {
                        true => (String::new(), String::new()),
                        false => (
                            format!("c{depth} = 0\n{pad}"),
                            format!("{pad}    c{depth} += 1\n"),
                        ),
                    };
                    format!("{start}{head} {{\n{step}{inner}{pad}}}")
                }
                _ => format!(
                    "if {} {{ {} }}",
                    self.test(1),
                    self.of(&["break", "continue"])
                ),
            };
            writeln!(code, "{pad}{line}").unwrap()
        }
        code
    }
    fn case(&mut self, k: usize) -> String {
        self.1 = [Known::Nothing, Known::Ints, Known::Floats, Known::Nothing][self.below(4)];
        let (list, number, starts, lists) = match self.1 {
            Known::Nothing => (
                "",
                "",
                ["same(0)", "same(0.0)", "a", "xs[0]"],
                ["ys", "xs", "same([1, 2, 3, 4, 5])"],
            ),
            Known::Ints => (
                ": Array<Int>",
                ": Int",
                ["0", "1", "a", "xs[0]"],
                ["ys", "xs", "[1, 2, 3, 4, 5]"],
            ),
            Known::Floats => (
                ": Array<Float64>",
                ": Float64",
                ["0.0", "1.0", "a", "xs[0]"],
                ["ys", "xs", "[0.5, 1.5, 2.5, 3.5, 4.5, 5.5]"],
            ),
        };
        let params = format!("xs{list}, ys{list}, a{number}, b{number}");
        let [t, s] = [0, 1].map(|_| self.of(&starts));
        let zs = self.of(&lists);
        let body = self.body(2, "        ");
        let through = match self.below(5) {
            0 => "    for w in [3, 1, 4, 1, 5, 9, 2, 6] {\n        i = w + n\n".into(),
            1 => "    var i = 0\n    while i < 70 {\n        i += 1\n".into(),
            _ => format!("    for i in {}..70 {{\n", self.of(&["0", "0", "3", "-4"])),
        };
        format!(
            "fn case{k}({params}) {{\n    var t = {t}\n    var s = {s}\n    var n = 2\n    var m = 1\n    var c1 = 0\n    var c2 = 0\n    var flag = false\n    var zs = {zs}\n    u = b\n{through}{body}    }}\n    print(\"case\", {k}, t, s, n, m, c1, c2, flag, zs, xs, ys)\n    return t\n}}\n"
        )
    }
}

#[test]
fn random_loops_agree_in_every_mode() {
    let mut source = String::from(HELPERS);
    // TAI_SEED tries other programs.
    let seed = std::env::var("TAI_SEED").map_or(20261224, |s| s.parse().unwrap());
    let mut random = Random(seed, Known::Nothing, vec![]);
    let mut calls = String::new();
    for k in 0..CASES {
        source += &random.case(k);
        for arguments in ARGUMENTS {
            // Behind a function that says nothing about its result, or the compiler would
            // refuse some of these calls.
            let arguments = arguments.map(|x| format!("same({x})")).join(", ");
            writeln!(calls, "print(attempt(case{k}({arguments})))").unwrap()
        }
    }
    source += r#"fn same(x) {
    d = {"x": x}
    return d["x"]
}
ints = same([3, -1, 4, 1, -5, 9, 2])
more = same([10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120])
floats = same([0.5, -1.25, 2.0, 1e300, 3.5, 0.0, -0.0])
reals = same([1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 9.5])
mixed = same([1, 2.5, 3, 4.5, 5, 6, 7])
short = same([7, 8])
"#;
    source += &calls;
    for depth in [0, 128, 9996, 9997, 9998, 9999, 10000] {
        writeln!(source, "print(attempt(below({depth}, 9)))").unwrap()
    }
    // Two functions that call each other reach the limit in half as many steps.
    for depth in [1, 2, 128, 4999, 5000, 5001, 9999, 10000, 10001] {
        writeln!(
            source,
            "print(attempt(odd({depth})), attempt(even({depth})))"
        )
        .unwrap()
    }
    let dir = std::env::temp_dir().join(format!("tai-loops-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let (file, native) = (dir.join("loops.tai"), dir.join("loops"));
    fs::write(&file, &source).unwrap();
    let tai = PathBuf::from(env!("CARGO_BIN_EXE_tai"));
    let run = |jit: &str| {
        let out = Command::new(&tai)
            .env("TAI_JIT", jit)
            .arg(&file)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let wanted = run("off");
    let built = Command::new(&tai)
        .arg("build")
        .arg(&file)
        .args(["--native", "-o"])
        .arg(&native)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let out = Command::new(&native).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for (mode, got) in [
        ("machine code", run("always")),
        ("native", String::from_utf8(out.stdout).unwrap()),
    ] {
        for (a, b) in wanted.lines().zip(got.lines()) {
            assert_eq!(a, b, "{mode}, in {}", dir.display());
        }
        assert_eq!(wanted.len(), got.len(), "{mode}");
    }
    // The cases are only worth something when many finish and many fail.
    let ended = wanted.lines().filter(|l| l.starts_with("case")).count();
    let total = CASES * ARGUMENTS.len();
    assert!(
        ended > total / 4 && ended < total * 9 / 10,
        "{ended} of {total}"
    );
    fs::remove_dir_all(dir).unwrap();
}
