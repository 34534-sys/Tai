// Machine code for any values against the interpreter.
use super::*;
use crate::jit::Mode;
use std::fmt::Write;

/// The address of a file next to the test programs, as a program can write it.
fn file(name: &str) -> String {
    format!("{}/tests/cases/{name}", env!("CARGO_MANIFEST_DIR")).replace('\\', "/")
}
/// A value with the type of everything in it, bit by bit.
fn exactly(x: &Value, out: &mut String) {
    match x {
        Value::F64(x) if x.is_nan() => out.push_str("NaN"),
        Value::F64(x) => write!(out, "{x}~{:x}", x.to_bits()).unwrap(),
        Value::Array(b) => {
            out.push('[');
            for x in b.iter() {
                exactly(&x, out);
                out.push(' ')
            }
            out.push(']')
        }
        Value::Dict(_) | Value::Struct(_) => {
            write!(out, "{}{{", x.ty()).unwrap();
            for (k, x) in x.parts().unwrap() {
                write!(out, "{k}:").unwrap();
                exactly(x, out);
                out.push(' ')
            }
            out.push('}')
        }
        // The number in its name is another one each time.
        Value::Function(f) => {
            write!(out, "{x}(").unwrap();
            for x in &f.taken {
                exactly(x, out);
                out.push(' ')
            }
            out.push(')')
        }
        x => write!(out, "{x:?}").unwrap(),
    }
}
/// When to make machine code.
#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    Plain,
    Always,
    /// Not for loops, which would take their functions with them.
    Functions,
    After(u64),
    /// Until there is no room for more functions.
    Few(usize),
    /// Nobody looks at the variables after an error, so loops may take their values.
    Ends(u64),
}
/// The error of a program, then all of its variables, and how many loops and functions
/// became machine code.
fn run(src: &str, how: How) -> (Vec<String>, [usize; 2]) {
    let mut vm = Vm::default();
    let (mode, limit) = match how {
        How::Plain => (Mode::Plain, 0),
        How::Always | How::Functions | How::Few(_) | How::Ends(0) => (Mode::Always, 0),
        How::After(work) | How::Ends(work) => (Mode::Auto, work),
    };
    vm.ends = matches!(how, How::Ends(_));
    *vm.jit.borrow_mut() = Jit::for_any_values(mode, limit);
    vm.jit.borrow_mut().hot.only_functions = how == How::Functions;
    if let (How::Few(most), Some(engine)) = (how, vm.jit.borrow_mut().engine.get()) {
        engine.most = most
    }
    let error = vm.execute(src, false).err().unwrap_or_default();
    let mut all = vec![error];
    for (n, (x, mutable, guard)) in &vm.stack {
        let mut line = format!("{n} {mutable} {guard:?} ");
        exactly(x, &mut line);
        all.push(line)
    }
    all.push(vm.rng.to_string());
    let made = vm.jit.borrow().hot.made;
    (all, made)
}
/// Runs it with and without machine code, and says what differs. What it leaves in memory
/// must be the same too.
fn compare(src: &str) -> Result<(Vec<String>, [usize; 2]), String> {
    let work = std::panic::AssertUnwindSafe(|| in_all_ways(src));
    std::panic::catch_unwind(work).unwrap_or_else(|_| Err("panic, see above".into()))
}
fn in_all_ways(src: &str) -> Result<(Vec<String>, [usize; 2]), String> {
    let (wanted, none) = run(src, How::Plain);
    assert_eq!(none, [0, 0]);
    let mut made = [0, 0];
    let few = How::Few(1 + src.len() % 9);
    for how in [
        How::Always,
        How::Functions,
        How::After(60),
        How::After(400),
        How::Ends(0),
        How::Ends(90),
        few,
    ] {
        let mut left = vec![];
        // Names and the like stay in memory after the first time.
        while left.len() < 2 || left.len() < 4 && left.last() != Some(&0) {
            forget_names();
            let before = memory::live();
            // A thread of `parallel_map` has no pool.
            let (got, count) = match how {
                How::Functions => pool::tests::without_pool(|| run(src, how)),
                _ => run(src, how),
            };
            let all = wanted.len().max(got.len());
            let failed = matches!(how, How::Ends(_)) && !wanted[0].is_empty();
            for i in 0..if failed { 1 } else { all } {
                let [a, b] = [&wanted, &got].map(|v| v.get(i).map_or("", |s| s));
                if a != b {
                    return Err(format!("{how:?}\nplain: {a}\n code: {b}"));
                }
            }
            drop(got);
            forget_names();
            left.push(memory::live() - before);
            match how {
                How::Always => made[0] = count[0],
                How::Functions => made[1] = count[1],
                _ => {}
            }
        }
        if left.last() != Some(&0) {
            return Err(format!("{how:?}\nblocks of memory left: {left:?}"));
        }
    }
    Ok((wanted, made))
}
/// Shorter programs that may still show the same.
fn shorter(src: &str) -> Vec<String> {
    let lines: Vec<_> = src.lines().collect();
    let without = |from: usize, to: usize| {
        let left = lines[..from].iter().chain(&lines[to..]);
        left.map(|s| format!("{s}\n")).collect::<String>()
    };
    let mut all = vec![];
    for (i, line) in lines.iter().enumerate() {
        // Without this line `while` would never end.
        let counts = i > 0 && lines[i - 1].starts_with("while");
        if line.ends_with('{') && !line.starts_with('}') {
            let mut deep = 0;
            for (j, inner) in lines.iter().enumerate().skip(i) {
                let [more, less] = ['{', '}'].map(|c| inner.matches(c).count() as i32);
                deep += more - less;
                if deep == 0 {
                    all.push(without(i, j + 1));
                    let inside = lines[i + 1..j].join("\n");
                    if !inside.contains("} else {") && !line.starts_with("fn") {
                        let rest = lines[j + 1..].join("\n");
                        let start = lines[..i].join("\n");
                        all.push(format!("{start}\n{inside}\n{rest}\n"))
                    }
                    break;
                }
            }
        } else if line.matches('{').count() == line.matches('}').count() && !counts {
            all.push(without(i, i + 1))
        }
    }
    all.sort_by_key(String::len);
    all
}
thread_local! {
    /// The programs of the tests that this thread runs, if somebody wants them.
    static SEEN: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}
/// All programs that the tests write by hand, and random ones.
pub fn programs(random: std::ops::Range<u64>) -> Vec<String> {
    SEEN.set(Some(vec![]));
    for test in [
        loops_by_hand,
        rows_by_hand,
        large_structs,
        structs_by_hand,
        functions_by_hand,
        moves_by_hand,
        arrays_by_hand,
        any_values_by_hand,
    ] {
        test()
    }
    let mut all = SEEN.take().unwrap();
    all.extend(random.map(|seed| Writer::new(seed).program()));
    all
}
/// Runs it without machine code and gives the error.
pub fn plainly(src: &str) -> String {
    run(src, How::Plain).0.remove(0)
}
/// The same on a thread with enough room, which owns the pool as in a program.
fn agree(src: &str) -> (Vec<String>, [usize; 2]) {
    if std::env::var("TAI_EACH").is_ok() {
        eprintln!("{src}\n")
    }
    SEEN.with_borrow_mut(|all| {
        if let Some(all) = all {
            all.push(src.into())
        }
    });
    pool::tests::with_pool(|| check(src))
}
/// Panics with a short program when there is a difference.
fn check(src: &str) -> (Vec<String>, [usize; 2]) {
    let mut what = match compare(src) {
        Ok(same) => return same,
        Err(what) => what,
    };
    let mut src = src.to_string();
    while let Some((less, still)) = shorter(&src)
        .into_iter()
        .find_map(|less| Some((less.clone(), compare(&less).err()?)))
    {
        (src, what) = (less, still)
    }
    panic!("{what}\n{src}")
}
#[test]
fn loops_by_hand() {
    let cases = [
        (
            "var xs = []\nfor i in 0..50 { xs = push(xs, i * 2) }\nvar t = 0\nfor x in xs { t = t + x }",
            "",
        ),
        ("var xs = [1, 2]\nfor i in 0..9 { xs = push(xs, 0.5) }", ""),
        (
            "var t = []\nfor x in [2.5, -2.5, -0.5, 0.49999999999999994, -0.2, 4503599627370497.5] { t = push(t, [round(x), int(x)]) }",
            "",
        ),
        (
            "var xs: Array<Int> = [1, 2]\nfor i in 0..9 { xs = push(xs, 0.5) }",
            "line 2: expected Int, got Float64",
        ),
        (
            "var xs = [1, 2, 3]\nfor i in 0..9 { xs = set_at(xs, i, 7) }",
            "line 2: index out of bounds",
        ),
        (
            "xs = [1, 2, 3]\nvar t = 0\nfor i in 0..9 {\n t = t + 1\n t = t + xs[i]\n}",
            "line 5: index out of bounds",
        ),
        (
            "var s = \"\"\nfor i in 0..40 { s = s + str(i) + \",\" }\nn = len(s)",
            "",
        ),
        ("var s = \"ก\"\nfor i in 0..5 { s = s + s[0] + s[i] }", ""),
        ("var s = \"ab\"\nfor i in 0..5 { s = s + s }", ""),
        (
            "var d = {}\nfor i in 0..50 {\n k = str(i % 7)\n if has(d, k) { d = put(d, k, d[k] + i) } else { d = put(d, k, i) }\n}",
            "",
        ),
        (
            "var d = {\"a\": 1}\nfor i in 0..5 { d = put(d, \"b\", d.c) }",
            "line 2: missing field c",
        ),
        (
            "var d = {\"a\": 1}\nfor i in 0..5 { d = put(d, \"b\", d[\"c\"]) }",
            "line 2: missing key c",
        ),
        (
            "struct P { x: Float64, y: Int }\nvar p = P(1.0, 2)\nfor i in 0..20 { p = P(p.x * 0.5 + f64(p.y), p.y + 1) }",
            "",
        ),
        (
            "struct P { b: Float64, a: Int }\nvar ps = []\nfor i in 0..20 { ps = push(ps, P(f64(i), i)) }\nvar t = 0.0\nfor p in ps { t = t + p.b * f64(p.a) }",
            "",
        ),
        (
            "struct P { x: Int }\nvar p = P(1)\nfor i in 0..20 { p = P(0.5) }",
            "line 3: expected Int, got Float64",
        ),
        (
            "struct In { z: Int, name: String }\nstruct Out { b: In, a: Array<Int>, c: In }\nvar all = []\nfor i in 0..30 {\n one = In(i, str(i) + \"x\")\n all = push(all, Out(one, [i, i + 1], In(0 - i, \"y\")))\n}\nvar s = \"\"\nvar t = 0\nfor o in all {\n s = s + o.b.name + o.c.name\n t = t + o.a[1] * o.b.z + o.c.z\n}",
            "",
        ),
        (
            "struct P { b: String, a: Int }\nvar p = P(\"0\", 0)\nfor i in 0..40 {\n p = P(p.b + str(i), 10 / (20 - i))\n}",
            "line 4: division by zero",
        ),
        (
            "struct P { b: String, a: Int }\nvar xs = [1, \"2\"]\nvar p = P(\"\", 0)\nfor i in 0..40 {\n p = P(str(i), xs[i % 2])\n}",
            "line 5: expected Int, got String",
        ),
        (
            "struct Empty {}\nstruct Has { e: Empty, x: Bool }\nvar h = Has(Empty(), false)\nfor i in 0..30 { h = Has(Empty(), h.x == false) }",
            "",
        ),
        (
            "struct P { b: Float64, a: Int }\nvar d = {}\nvar n = 0\nfor i in 0..60 {\n p = P(f64(i), i)\n d = put(d, str(i % 9), p)\n q = d[str(i % 5 % (i + 1))]\n n = n + q.a\n if p == q { n = n + len(json_encode(p)) }\n}",
            "",
        ),
        (
            "var a = 1\nfor i in 0..20 { a = a * 1000 }",
            "line 2: integer overflow",
        ),
        (
            "var a = 5\nfor i in 0..20 { a = 10 / (a - 1) }",
            "line 2: division by zero",
        ),
        (
            "var a = 1\nfor i in 0..20 { a = a + 0.5 }",
            "line 2: expected Int, got Float64",
        ),
        (
            "var a = 1\nfor i in 0..20 { a = \"x\" + a }",
            "line 2: expected String, got Int",
        ),
        (
            "var xs = [[1], [2, 3]]\nvar t = 0\nfor x in xs { for y in x { t = t + y } }\nxs = push(xs, xs)",
            "",
        ),
        ("var xs = [1]\nfor x in [1, 2, 3] { xs = push(xs, xs) }", ""),
        ("var xs = [1, 2, 3]\nfor x in xs { xs = push(xs, x) }", ""),
        (
            "var xs = [1, \"a\", 0.5, true]\nvar s = \"\"\nfor x in xs { s = s + str(x) }",
            "",
        ),
        (
            "var xs = [1, \"a\", 0.5, true]\nvar t = 0\nfor x in xs { t = t + x }",
            "line 3: expected String, got Int",
        ),
        // Arrays that hold missing values, that have room for them and that lose it.
        (
            "var xs = [1, na(), 3]\nvar n = 0\nvar t = 0\nfor i in 0..30 {\n x = xs[i % 3]\n if is_na(x) { n = n + 1 } else { t = t + x }\n}\nfor x in xs { if x == na() { n = n + 1 } }",
            "",
        ),
        (
            "var xs = [2.5, na()]\nvar t = 0.0\nfor i in 0..30 { t = t + xs[i / 20] }",
            "line 3: expected number, got Missing",
        ),
        (
            "xs = [1, na(), 3]\nys = [1, 2]\nzs = [\"a\", na(), 2.5, [1], {\"a\": na()}]\nvar n = 0\nfor i in 0..30 {\n if is_na(xs[i % 3]) { n = n + 1 }\n if is_na(ys[i % 2]) || is_na(str(i)) || is_na([i]) || is_na(i) { n = n + 1000 }\n if is_na(zs[i % 5]) == is_na(na()) { n = n + 10 }\n if !is_na(zs[4].a) { n = n + 2000 }\n}\nv = na()\nw = is_na(v)",
            "",
        ),
        (
            "xs = [1, na()]\nvar n = 0\nfor i in 0..30 { if is_na(xs[i / 10]) { n = n + 1 } }",
            "line 3: index out of bounds",
        ),
        (
            "var xs = set_at([1, na()], 1, 5)\nvar t = 0\nfor i in 0..40 {\n t = xs[i % len(xs)]\n xs = push(xs, i % 5 - 9223372036854775807 - 1)\n xs = set_at(xs, i / 2, t)\n}\nfor x in xs { t = x }",
            "",
        ),
        (
            "var xs = set_at([0.5, na()], 1, 1.5)\nvar t = 0.0\nfor i in 0..40 {\n t = t + xs[i % len(xs)]\n xs = push(xs, t)\n xs = set_at(xs, i / 2, xs[i])\n}\nfor x in xs { t = t + x }",
            "",
        ),
        (
            "var xs = [1]\nvar ys = [0.5]\nfor i in 0..40 {\n if i % 9 == 4 { xs = push(xs, na())\n ys = set_at(ys, i / 9, na()) }\n xs = push(xs, i)\n ys = push(ys, 0.5)\n}",
            "",
        ),
        (
            "var xs = []\nvar n = 0\nfor i in 0..40 {\n xs = push(xs, i % 3 == 0)\n if xs[i / 2] { n = n + 1 }\n xs = set_at(xs, i / 3, n > 5)\n}\nfor x in xs { if x { n = n + 1 } }\nfor i in 0..20 { xs = push(xs, i) }",
            "",
        ),
        (
            "var i = 0\nvar s = \"\"\nwhile i < 20 {\n i = i + 1\n if i % 3 == 0 { continue }\n if i == 17 { break }\n s = s + str(i)\n}",
            "",
        ),
        (
            "var i = 0\nwhile i { i = i + 1 }",
            "line 2: expected Bool, got Int",
        ),
        (
            "var a = 0\nfor i in 0..20 { if a { a = 1 } }",
            "line 2: expected Bool, got Int",
        ),
        (
            "for i in 0..20 { assert(i < 9) }",
            "line 1: assertion failed",
        ),
        ("for i in 0..20 { fail(\"no \" + str(i)) }", "line 1: no 0"),
        (
            "for i in 0..20 {\n var x = i\n x = push(x, 1)\n}",
            "line 3: invalid arguments to push",
        ),
        (
            "var xs = split(\"a b c d\", \" \")\nvar s = \"\"\nfor i in 0..20 { for x in xs { s = s + x } }",
            "",
        ),
        (
            "var good = 0\nvar why = []\nfor i in 0..20 {\n r = attempt(60 / (i % 4))\n if r.ok { good = good + r.value } else { why = push(why, r[\"error\"]) }\n}",
            "",
        ),
        (
            "var s = \"\"\nxs = [\"a\", \"bc\", \"d\"]\nfor i in 0..20 { s = str(attempt(s + xs[i / 3] + str(i))[\"value\"]) }",
            "",
        ),
        (
            "var t = 0\nfor i in 0..20 { t = t + attempt(i / 3).value + 100 / (12 - i) }",
            "line 2: division by zero",
        ),
        (
            "var all = []\nfor i in 0..9 { all = push(all, attempt(attempt([i, 1 / (i % 2)]).value)) }",
            "",
        ),
        (
            "var all = []\nfor i in 0..9 { all = push(all, attempt(fail(\"no \" + str(i)))) }",
            "",
        ),
        (
            "for i in 0..9 { attempt(i) + 1 }",
            "line 1: expected number, got Dict",
        ),
        // The last digits are the same whoever works them out.
        (
            "var s = []\nfor i in 0..40 {\n x = 1.0 / f64(i + 3)\n s = push(s, [pow(x, 2), pow(x, 2.0), pow(x, i % 5), pow(i, 2), pow(x, 0.5), pow(x, -1), pow(x, 3), pow(1.5, i)])\n}",
            "",
        ),
    ];
    for (src, error) in cases {
        let (all, made) = agree(src);
        assert_eq!(all[0], error, "{src}");
        assert!(made[0] > 0, "no code for\n{src}")
    }
}
#[test]
fn rows_by_hand() {
    let cases = [
        (
            "var s = []\nfor r in csv_rows(\"rows\") {\n if len(r) < 2 { continue }\n s = push(s, r[0] + r[1])\n}",
            "",
        ),
        (
            "var n = 0\nfor i in 0..5 { for r in csv_rows(\"rows\") {\n n = n + len(r)\n if n % 7 == i { break }\n} }",
            "",
        ),
        (
            "fn find(k) {\n for r in csv_rows(\"rows\") { if r[0] == k { return r } }\n return []\n}\nvar s = []\nfor k in [\"a\", \"z\", \"none\", \"b c\"] { s = push(s, find(k)) }",
            "",
        ),
        (
            "var all = []\nfor r in csv_rows(\"rows\") { for q in csv_rows(\"rows\") { all = push(all, [r[0], q]) } }",
            "",
        ),
        (
            "var n = 0\nfor r in csv_rows(\"broken\") { n = n + 1 }",
            "line 2: CSV record 3: unclosed quote",
        ),
        (
            "var n = 0\nfor r in csv_rows(\"rows\") {\n n = n + 1\n parse_int(r[1])\n}",
            "line 4: invalid Int",
        ),
        (
            "var n = 0\nfor i in 0..5 { for r in csv_rows(\"none\") { n = n + 1 } }",
            "line 2: none: no such file or folder",
        ),
        (
            "var n = 0\nfor i in 0..5 { for r in csv_rows(i) { n = n + 1 } }",
            "line 2: csv_rows expects a path",
        ),
        (
            "fn all() {\n var n = 0\n for r in csv_rows(\"broken\") { n = n + 1 }\n return n\n}\nvar s = []\nfor i in 0..5 { s = push(s, attempt(all())) }",
            "",
        ),
    ];
    for (src, error) in cases {
        let mut src = src.to_string();
        for name in ["rows", "broken"] {
            let path = format!("csv_rows(\"{}\")", file(&format!("{name}.csv")));
            src = src.replace(&format!("csv_rows(\"{name}\")"), &path)
        }
        let (all, made) = agree(&src);
        if !cfg!(windows) || !error.contains("os error") {
            assert_eq!(all[0], error, "{src}")
        }
        assert!(made != [0, 0], "no code for\n{src}")
    }
}
#[test]
fn large_structs() {
    for count in [16, 17, 31, 32, 40] {
        let names: Vec<_> = (0..count).rev().map(|i| format!("f{i}: Int")).collect();
        let args: Vec<_> = (0..count).map(|k| format!("i * {k}")).collect();
        let (names, args) = (names.join(", "), args.join(", "));
        let src = format!(
            "struct P {{ {names} }}\nvar t = 0\nfor i in 0..40 {{\n p = P({args})\n t = t + p.f0 + p.f3 - p.f15\n}}"
        );
        let (all, made) = agree(&src);
        assert_eq!((all[0].as_str(), made[0]), ("", 1), "{count}")
    }
}
/// Structs whose fields are in registers, and the places where somebody needs all of one.
#[test]
fn structs_by_hand() {
    let start = "struct P { y: Float64, x: Float64 }\nstruct Q { z: Float64, n: Int, ok: Bool }\nstruct Wide { a: Int, b: Int, c: Int, d: Int, e: Int, f: Int, g: Int, h: Int, i: Int }\nstruct None { }\nfn step(p: P) -> P = P(p.x * 0.5 + p.y, p.y * 0.5 + 1.0)\nfn next(q: Q) -> Q {\n if q.n % 5 == 4 { return Q(q.z, q.n + 1, !q.ok) }\n return Q(q.z + 0.5, q.n + 1, q.ok)\n}\n";
    let cases = [
        // The loop puts it back, whether it changed or not.
        ("var p = P(1.0, 2.0)\nfor i in 0..40 { p = step(p) }", ""),
        (
            "var p = P(1.0, 2.0)\nold = p\nfor i in 0..40 { if i > 50 { p = step(p) } }",
            "",
        ),
        (
            "var p = P(1.0, 2.0)\nall = [p, p]\nfor i in 0..40 { p = P(p.x, p.y + all[0].x) }",
            "",
        ),
        // Both fields are read before one changes.
        (
            "var p = P(1.0, 2.0)\nfor i in 0..41 { p = P(p.x, p.y) }",
            "",
        ),
        (
            "var a = P(1.0, 2.0)\nvar b = P(3.0, 4.0)\nfor i in 0..41 {\n t = a\n a = b\n b = t\n}",
            "",
        ),
        (
            "var q = Q(0.0, 0, true)\nfor i in 0..40 { q = next(next(q)) }",
            "",
        ),
        (
            "var n = 0\nfor i in 0..40 { n = n + next(Q(0.5, i, false)).n + Q(1.0, i, true).n }",
            "",
        ),
        // Somebody needs all of it.
        (
            "var all = []\nvar q = Q(0.0, 0, true)\nfor i in 0..40 {\n q = next(q)\n if i % 9 == 0 { all = push(all, q) }\n}",
            "",
        ),
        (
            "var s = \"\"\nvar q = Q(0.0, 0, true)\nfor i in 0..40 {\n q = next(q)\n q = next(q)\n if i % 9 == 0 { s = s + str(q) }\n}",
            "",
        ),
        (
            "var d = {}\nvar q = Q(0.0, 0, true)\nfor i in 0..40 {\n q = next(q)\n d = put(d, str(i % 3), q)\n r = d[\"0\"]\n q = Q(r.z, q.n, r.ok)\n}",
            "",
        ),
        (
            "fn f(n) {\n var q = Q(0.0, 0, true)\n for i in 0..n { q = next(q) }\n return q\n}\nvar l = []\nfor i in 0..20 { l = push(l, f(i)) }",
            "",
        ),
        (
            "fn f(q: Q, n: Int) -> Q {\n var r = q\n var i = 0\n while i < n {\n  r = next(r)\n  i = i + 1\n  if r.n > 12 { return r }\n }\n return q\n}\nvar l = []\nvar q = Q(9.0, 1, false)\nfor i in 0..20 { l = push(l, f(q, i)) }",
            "",
        ),
        (
            "fn f(q: Q, n: Int) -> Q {\n if n == 0 { return q }\n return f(next(q), n - 1)\n}\nvar q = Q(9.0, 1, false)\nfor i in 0..20 { q = f(q, i) }",
            "",
        ),
        (
            "struct R { q: Q, s: String }\nvar r = R(Q(0.0, 0, true), \"a\")\nfor i in 0..40 {\n q = next(r.q)\n t = next(q)\n r = R(t, r.s)\n}",
            "",
        ),
        (
            "var qs = [Q(0.0, 0, true), Q(1.0, 1, false)]\nfor i in 0..40 {\n var q = qs[i % 2]\n q = next(q)\n q = Q(q.z, q.n + 1, q.ok)\n qs = set_at(qs, i % 2, q)\n}",
            "",
        ),
        // Values of no known type, NaN, and the sign of zero.
        (
            "var p = P(0.0, -0.0)\nfor i in 0..40 { p = P(p.y, 0.0 - p.x) }",
            "",
        ),
        (
            "var p = P(1.0, 2.0)\nfor i in 0..40 { p = P(p.x * 1e300, p.x * 1e300 - p.y * 1e300) }",
            "",
        ),
        (
            "vs = json_decode(\"[1, 2, 3]\")\nvar q = Q(0.0, 0, true)\nfor i in 0..40 { q = Q(q.z, vs[i % 3], q.ok) }",
            "",
        ),
        // Too many fields, and none.
        (
            "var w = Wide(1, 2, 3, 4, 5, 6, 7, 8, 9)\nfor i in 0..40 { w = Wide(w.b, w.c, w.d, w.e, w.f, w.g, w.h, w.i, w.a) }",
            "",
        ),
        ("var e = None()\nfor i in 0..40 { e = None() }", ""),
        // The struct is as it was before the line with the error.
        (
            "var q = Q(0.0, 9223372036854775800, true)\nfor i in 0..40 { q = next(q) }",
            "integer overflow",
        ),
        (
            "var q = Q(0.0, 0, true)\nfor i in 0..40 {\n q = next(q)\n q = Q(1.0 / f64(30 - i), q.n, q.ok)\n}",
            "zero",
        ),
        (
            "var q = Q(0.0, 0, true)\nfor i in 0..40 {\n q = next(q)\n if i == 33 { q = Q(q.z, q.z, q.ok) }\n}",
            "expected Int",
        ),
        (
            "var q = Q(0.0, 0, true)\nfor i in 0..40 {\n q = next(q)\n if i == 33 { q = push(q, 1) }\n}",
            "line",
        ),
        (
            "var q = Q(0.0, 0, true)\nfor i in 0..40 {\n q = next(q)\n if i == 33 { x = q.no }\n}",
            "line",
        ),
        // Errors that somebody catches.
        (
            "fn f(n: Int) -> Q {\n var q = Q(0.0, 0, true)\n for i in 0..n { q = Q(q.z, 100 / (8 - i), q.ok) }\n return q\n}\nvar l = []\nfor i in 0..20 { l = push(l, attempt(f(i))) }",
            "",
        ),
        (
            "var q = Q(0.0, 0, true)\nvar l = []\nfor i in 0..40 {\n q = next(q)\n q = next(q)\n if i % 10 == 9 { l = push(l, attempt(Q(q.z, 7 / (i - 19), q.ok))) }\n}",
            "",
        ),
    ];
    for (src, error) in cases {
        let (all, made) = agree(&format!("{start}{src}"));
        let same = if error.is_empty() {
            all[0].is_empty()
        } else {
            all[0].contains(error)
        };
        assert!(same, "{}\n{src}", all[0]);
        assert!(made != [0, 0], "no code for\n{src}")
    }
}
#[test]
fn functions_by_hand() {
    let cases = [
        (
            "fn f(s) { return s + \"x\" }\nvar s = \"\"\nfor i in 0..20 { s = f(s) }",
            "",
        ),
        (
            "fn f(n: Int) -> Int { if n < 2 { return n }\n return f(n - 1) + f(n - 2) }\nvar t = 0\nfor i in 0..12 { t = f(i) }",
            "",
        ),
        (
            "struct T { l: Array, r: Array }\nfn make(n) { if n == 0 { return [] }\n return [make(n - 1), make(n - 1)] }\nfn count(t) { if len(t) == 0 { return 1 }\n return count(t[0]) + count(t[1]) + 1 }\nvar n = 0\nfor i in 0..4 { n = n + count(make(i)) }",
            "",
        ),
        (
            "fn f(n) { return f(n + 1) }\nfor i in 0..3 { f(i) }",
            "line 1: call depth exceeded",
        ),
        (
            "fn f(n: Int) -> Int { return n }\nvar x = 0\nfor i in 0..3 { x = f(0.5) }",
            "line 3: expected Int, got Float64",
        ),
        (
            "fn f(n) -> Int { return n }\nvar x = 0\nfor i in 0..3 { x = f(0.5) }",
            "line 3: expected Int, got Float64",
        ),
        (
            "fn f(n) {\n if n > 3 { return \"a\" }\n}\nvar s = []\nfor i in 0..9 { s = push(s, f(i)) }",
            "",
        ),
        (
            "fn f(xs, i) { return xs[i] }\nxs = [1, 2]\nfor i in 0..9 {\n f(xs, i)\n}",
            "line 1: index out of bounds",
        ),
        (
            "fn g(x) { return attempt(1 / x) }\nvar s = []\nfor i in 0..5 { s = push(s, g(i)) }",
            "",
        ),
        (
            "fn g(x) {\n r = attempt(1 / x)\n return h(x)\n}\nfn h(x) { return 5 / (3 - x) }\nvar s = []\nfor i in 0..5 { s = push(s, g(i)) }",
            "line 5: division by zero",
        ),
        (
            "fn f(a, b, c, d, e, g, h, i) { return a + b + c + d + e + g + h + i }\nvar t = 0\nfor i in 0..5 { t = f(i, 1, 2, 3, 4, 5, 6, t) }",
            "",
        ),
        (
            "fn f(a) { for x in a { if x > 3 { return x } }\n return 0 }\nvar t = 0\nfor i in 0..5 { t = t + f([i, i + 1, i + 2]) }",
            "",
        ),
        // The first of two errors ends the program. Fields are checked when all are there.
        (
            "fn f(i) { return 6 / (3 - i) }\nfn g(i) { return 9223372036854775805 + i }\nvar xs = [1, 2, 3, 4, 5, 6, 7]\nfor i in 0..9 { xs = set_at(xs, f(i), g(i)) }",
            "line 1: division by zero",
        ),
        (
            "fn g(i) { return 9223372036854775805 + i }\nvar xs = [1, 2, 3, 4, 5, 6, 7, 8]\nfor i in 0..9 { xs = set_at(xs, i * 3, g(i)) }",
            "line 1: integer overflow",
        ),
        (
            "struct T { a: Int, b: Int }\nvar t = []\nfor x in [1, 2, \"x\", 3, 0] {\n t = push(t, attempt(T(x, 6 / len(t))))\n t = push(t, attempt(T(x, 6 / (len(t) - 5))))\n}",
            "",
        ),
        (
            "fn f(n) {\n if n == 0 { return 0 }\n return f(n - 1) + 1\n}\nvar t = []\nfor i in 120..135 { t = push(t, attempt(f(i))) }",
            "",
        ),
    ];
    for (src, error) in cases {
        let (all, made) = agree(src);
        assert_eq!(all[0], error, "{src}");
        assert!(made != [0, 0], "no code for\n{src}")
    }
}

/// Values that change where they are, and others that must not.
#[test]
fn moves_by_hand() {
    let swap =
        "fn swap(xs, i, j) {\n old = xs[i]\n return set_at(set_at(xs, i, xs[j]), j, old)\n}\n";
    let bag = "struct S { items: Array<Int>, name: String, n: Int }\n";
    let grow = "fn grow(a) { return push(a, 1) }\n";
    let cases = [
        (
            "SWAP var xs = [5, 3, 9, 1]\nfor k in 0..20 { xs = swap(xs, k % 4, k * 3 % 4) }",
            "",
        ),
        // The name is a text in the Dict itself, which goes away.
        (
            "var d = {\"k\": \"k\"}\nvar s = []\nfor i in 0..20 {\n d = put(d, \"k\", \"k\" + \"\")\n d = put(d, d[\"k\"], str(i))\n s = push(s, d.k)\n}",
            "",
        ),
        // Somebody else has the array as well.
        (
            "SWAP a = [\"a\", \"b\", \"c\"]\nvar b = a\nvar s = []\nfor k in 0..20 {\n old = b\n b = swap(b, k % 3, 1)\n s = push(s, old)\n c = swap(a, 0, 2)\n}",
            "",
        ),
        // It fails after some of it was changed.
        (
            "SWAP var xs = [5, 3, 9, 1]\nvar s = []\nfor k in 0..20 {\n r = attempt(swap(xs, k % 4, k % 6))\n if r.ok { xs = r.value } else { s = push(s, xs) }\n}",
            "",
        ),
        (
            "SWAP var xs = [5, 3, 9, 1]\nfor k in 0..20 { xs = swap(xs, 0, k) }",
            "line 3: index out of bounds",
        ),
        (
            "fn sort(xs, a, b) {\n if b - a < 1 { return xs }\n var v = xs\n p = v[b]\n var i = a\n for j in a..b { if v[j] < p {\n  t = v[i]\n  v = set_at(v, i, v[j])\n  v = set_at(v, j, t)\n  i = i + 1\n } }\n t = v[i]\n v = set_at(v, i, v[b])\n v = set_at(v, b, t)\n v = sort(v, a, i - 1)\n return sort(v, i + 1, b)\n}\nvar xs = []\nfor i in 0..40 { xs = push(xs, i * 17 % 41) }\nys = sort(xs, 0, 39)\nfor i in 0..5 { xs = sort(xs, 0, 39 - i) }",
            "",
        ),
        (
            "fn add(h, x) {\n var v = push(h, x)\n var i = len(v) - 1\n while i > 0 && v[(i - 1) / 2] > v[i] {\n  up = (i - 1) / 2\n  t = v[up]\n  v = set_at(v, up, v[i])\n  v = set_at(v, i, t)\n  i = up\n }\n return v\n}\nvar h = []\nfor i in 0..40 { h = add(h, 0.5 * f64(i * 7 % 41)) }",
            "",
        ),
        // Arrays in arrays, and in a Dict.
        (
            "var g = []\nfor i in 0..4 { g = push(g, [i, i]) }\nfirst = g\nfor i in 0..30 {\n g = set_at(g, i % 4, set_at(g[i % 4], i % 2, i))\n g = set_at(g, i % 3, push(g[i % 3], i))\n}",
            "",
        ),
        (
            "var g = [[[1], [2]], [[3], [4]]]\nfor i in 0..30 { g = set_at(g, i % 2, set_at(g[i % 2], 1, push(g[i % 2][1], i))) }",
            "",
        ),
        (
            "var g = [[1, 2], [3, 4]]\nfor i in 0..30 {\n var row = g[i % 2]\n row = set_at(row, 0, i)\n if i % 7 == 0 { row = push(row, row[0]) }\n g = set_at(g, i % 2, row)\n if i % 5 == 0 { row = push(row, 0) }\n}",
            "",
        ),
        // The row is read again before it comes back.
        (
            "var g = [[1, 2], [3, 4]]\nvar s = []\nfor i in 0..30 {\n var row = g[i % 2]\n row = set_at(row, 0, i)\n s = push(s, g[i % 2][0] + len(g))\n g = set_at(g, i % 2, row)\n}",
            "",
        ),
        (
            "var g = [[1, 2], [3, 4]]\nfor i in 0..30 { g = set_at(g, i % 2, push(g[(i + 1) % 2], i)) }",
            "",
        ),
        (
            "var g = [[1, 2], [3, 4]]\nvar i = 0\nwhile i < 30 {\n var row = g[i % 2]\n i = i + 1\n row = push(row, i)\n g = set_at(g, i % 2, row)\n}",
            "",
        ),
        (
            "var d = {}\nfor i in 0..40 {\n k = str(i % 5)\n if has(d, k) { d = put(d, k, push(d[k], i)) } else { d = put(d, k, [i]) }\n}",
            "",
        ),
        (
            "var d = {\"a\": [1], \"b\": [2]}\nfor i in 0..40 { d = put(d, \"a\", push(d.b, len(d.a))) }",
            "",
        ),
        (
            "var d = {\"a\": {\"n\": 1}}\nfor i in 0..20 { d = put(d, \"a\", put(d.a, str(i), put(d.a, \"n\", i))) }",
            "",
        ),
        (
            "var d = {\"a\": [1]}\nfor i in 0..20 { d = put(d, \"a\", push(d.a, d.c)) }",
            "line 2: missing field c",
        ),
        // Structs that are made again with one field changed.
        (
            "BAG var s = S([], \"\", 0)\nfor i in 0..40 { s = S(push(s.items, i), s.name, s.n + 1) }",
            "",
        ),
        (
            "BAG fn add(s, x) { return S(push(s.items, x), s.name + str(x), s.n + 1) }\nvar s = S([], \"\", 0)\nvar all = []\nfor i in 0..40 {\n s = add(s, i)\n if i % 9 == 0 { all = push(all, s) }\n}",
            "",
        ),
        (
            "BAG var s = S([1], \"\", 0)\nfor i in 0..40 { s = S(push(s.items, len(s.items)), s.name, s.items[0]) }",
            "",
        ),
        (
            "BAG var s = S([1], \"\", 0)\nfor i in 0..40 { s = S(push(s.items, i), s.name, 7 / (20 - i)) }",
            "line 3: division by zero",
        ),
        (
            "BAG var all = [S([1], \"a\", 1), S([2], \"b\", 2)]\nfor i in 0..40 {\n one = all[i % 2]\n all = set_at(all, i % 2, S(push(one.items, i), one.name, one.n))\n}",
            "",
        ),
        // The same array twice.
        (
            "fn both(a, b) {\n c = push(a, 7)\n return push(c, len(b))\n}\nvar xs = [1]\nfor i in 0..20 { xs = both(xs, xs) }",
            "",
        ),
        (
            "GROW fn both(a, b) { return len(a) * 100 + len(b) }\nfn alike(a) {\n b = push(a, 1)\n return slice(b, 0, len(b) - 1)\n}\nvar s = []\nfor i in 0..20 {\n var xs = [i]\n s = push(s, both(xs, grow(xs)))\n var ys = [i]\n s = push(s, both(grow(ys), ys))\n var zs = [i]\n if zs == alike(zs) { s = push(s, 0) }\n}",
            "",
        ),
        // Somebody still needs it: the next round, what comes after the loop, one of two
        // blocks, the round after `continue`, and the Dict that gets a name.
        (
            "GROW xs = [1, 2]\nvar s = []\nfor i in 0..20 { s = push(s, grow(xs)) }",
            "",
        ),
        (
            "GROW fn last(n) {\n var xs = []\n var ys = []\n for i in 0..n {\n  xs = [i]\n  ys = grow(xs)\n }\n return [xs, ys]\n}\nvar s = []\nfor i in 0..20 { s = push(s, last(i)) }",
            "",
        ),
        (
            "GROW var s = []\nfor i in 0..20 {\n var xs = [i, 2]\n ys = grow(xs)\n if i % 2 == 0 { s = push(s, len(xs)) } else { s = push(s, len(ys)) }\n}",
            "",
        ),
        (
            "GROW fn some(n) {\n var s = []\n var xs = [1]\n for i in 0..n {\n  k = len(xs)\n  if i % 2 == 0 {\n   s = push(s, grow(xs))\n   continue\n  }\n  xs = [k, i]\n }\n return s\n}\nvar s = []\nfor i in 0..20 { s = some(i) }",
            "",
        ),
        (
            "fn line(s) { return s + \",\" }\nfn add(d, i) {\n k = str(i % 7)\n return put(d, k, line(k))\n}\nvar d = {}\nfor i in 0..20 {\n k = str(i % 7)\n d = put(d, k + \"b\", line(k))\n d = put(d, k, line(k))\n d = add(d, i)\n}",
            "",
        ),
        ("var xs = [[1]]\nfor i in 0..5 { xs = push(xs, xs) }", ""),
        (
            "var xs = [[1]]\nfor i in 0..5 { xs = set_at(xs, 0, xs) }",
            "",
        ),
        (
            "var d = {\"a\": 1}\nfor i in 0..5 { d = put(d, str(i), d) }",
            "",
        ),
        // A shorter array.
        (
            "var q = [1, 2, 3]\nvar t = 0\nwhile len(q) > 0 {\n x = q[0]\n q = slice(q, 1, len(q))\n t = t + x\n if t < 60 { q = push(q, x + 1) }\n}",
            "",
        ),
        (
            "var q = [\"a\", \"b\", \"c\"]\nfor i in 0..20 {\n old = q\n q = push(slice(q, 1, len(q)), q[0] + old[1])\n}",
            "",
        ),
        (
            "var q = [1, 2, 3]\nfor i in 0..20 { q = slice(q, 0, len(q) - 1) }",
            "line 2: slice out of bounds, got 0 to -1 for length 0",
        ),
        (
            "fn left(xs) { return len(xs) }\nvar xs = [1, 2, 3, 4, 5]\nvar t = 0\nwhile left(xs) > 0 {\n xs = slice(xs, 1, len(xs))\n t = t + 1\n}",
            "",
        ),
        // Text that gets longer inside of something else.
        (
            "BAG var d = {\"a\": \"ก\"}\nvar s = S([], \"\", 0)\nfor i in 0..300 {\n d = put(d, \"a\", d.a + \"é\")\n s = S(s.items, s.name + \"ab\", i)\n}",
            "",
        ),
        (
            "fn line(s, i) { return s + str(i) + \",\" }\nvar s = \"\"\nvar half = \"\"\nfor i in 0..200 {\n s = line(s, i)\n if i == 100 { half = s }\n}",
            "",
        ),
        // Whoever leaves a loop or a function early.
        (
            "fn upto(xs, n) {\n var v = xs\n for x in v {\n  v = push(v, x)\n  if len(v) > n { return v }\n  if len(v) == n { break }\n }\n v = push(v, 0)\n return v\n}\nvar s = []\nfor i in 0..20 { s = push(s, upto([1, 2, 3], i % 8)) }",
            "",
        ),
        (
            "var xs = []\nvar ys = [0]\nfor i in 0..40 {\n if i % 3 == 0 {\n  xs = ys\n  continue\n }\n ys = push(xs, i)\n if i == 35 { break }\n xs = []\n}",
            "",
        ),
        (
            "BAG var d = {\"xs\": [\"a\"]}\nvar s = S([1], \"\", 0)\nvar all = []\nfor i in 0..12 {\n if i % 3 == 0 { all = push(push(all, d), s) }\n d = put(d, \"xs\", push(d.xs, str(i)))\n s = S(push(s.items, i), s.name, i)\n}",
            "",
        ),
        // Any type.
        (
            "fn put_in(x, i) {\n if i % 2 == 0 { return push(x, i) }\n return x\n}\nvar xs = [1]\nvar mixed = [1, \"a\"]\nfor i in 0..20 {\n xs = put_in(xs, i)\n mixed = put_in(mixed, i)\n}",
            "",
        ),
        (
            "var parts = [[1], {\"a\": 1}, \"x\"]\nfor i in 0..20 { parts = set_at(parts, 0, push(parts[0], i)) }",
            "",
        ),
    ];
    for (src, error) in cases {
        let mut src = src.to_string();
        for (name, text) in [("SWAP ", swap), ("BAG ", bag), ("GROW ", grow)] {
            src = src.replace(name, text)
        }
        let (all, made) = agree(&src);
        assert_eq!(all[0], error, "{src}");
        assert!(made[0] > 0, "no code for\n{src}")
    }
}
/// Numbers that are asked for again, and tests that the code may leave out.
pub fn numbers() -> Vec<String> {
    // What fails has a line that says so.
    let cases = [
        // The same number again, after something in it has changed or not.
        "var a = 1\nvar s = 0\nfor i in 0..40 {\n x = a * 3 + i\n a = a % 7 + 1\n y = a * 3 + i\n s = s + x * y + a * 3\n}",
        "var xs = [1, 2, 3]\nvar s = 0\nfor i in 0..40 {\n k = i % 3\n if xs[k] < 9 { xs = set_at(xs, k, xs[k] + 1) }\n s = s + xs[k]\n if xs[k] == 5 { xs = [xs[k], 2, xs[k] + 1] }\n s = s + xs[k]\n}",
        "struct P { a: Int, x: Float64 }\nvar p = P(1, 0.5)\nvar s = 0.0\nfor i in 0..40 {\n s = s + p.a * p.x\n if p.a > 20 { p = P(p.a - 19, p.x) } else { p = P(p.a + 2, p.x * 1.5) }\n s = s + p.a * p.x + p.a * p.x\n}",
        "var d = {\"a\": 1, \"b\": 2}\nvar s = 0\nfor i in 0..40 {\n s = s + d[\"a\"] + d.b\n d = put(d, \"a\", d.b % 5)\n s = s + d[\"a\"] + d.b\n if i % 3 == 0 { d = put(d, \"b\", d.a + i) }\n s = s + d.b * d[\"a\"]\n}",
        // Only one way knows it, or both do.
        "var s = 0\nfor i in 0..40 {\n var a = i\n if i % 3 == 0 { s = s + a * a } else { a = a + 1 }\n s = s + a * a\n if a * a > 50 && a * a < 500 || a % 5 == 2 { s = s - a * a }\n s = s + a % 5\n}",
        "var s = 0\nvar xs = [4, 0, 2, 1]\nfor i in 0..40 {\n k = i % 6\n if k < 4 && xs[k] > 0 || i % 7 == 0 && k < 4 { s = s + xs[k] } else { if k < 4 { s = s - xs[k] - 1 } }\n b = k > 4 || xs[k % 4] == 2\n if !b { s = s + xs[k % 4] }\n}",
        "var s = 0\nfor i in 0..40 {\n var a = i % 5\n r = attempt(100 / a + a * 7)\n if r.ok { s = s + r.value }\n s = s + a * 7\n a = a + 1\n s = s + 100 / a + a * 7\n}",
        // From one round to the next, and after the last one.
        "var a = 3\nvar s = 0\ns = a * 5\nfor i in 0..40 {\n s = s + a * 5\n for k in 0..3 { s = s + a * 5 + k\n  if k == 1 { a = (a + i) % 11 } }\n s = s + a * 5\n}\ns = s + a * 5",
        "var i = 0\nvar s = 0\nvar xs = [1, 5, 2, 8, 3, 9]\nfor n in 0..40 {\n i = 0\n while i < 6 {\n  if xs[i] > n % 9 { break }\n  i = i + 1\n }\n if i < 6 { s = s + xs[i] * i }\n while i > 0 && xs[i - 1] > 2 { i = i - 1\n  if i == n % 4 { continue }\n  s = s + xs[i] }\n s = s + i * i\n}",
        "var s = 0\nvar xs = [5, 3, 8, 1, 9, 2]\nfor n in 0..20 {\n for i in 1..len(xs) {\n  x = xs[i]\n  var j = i - 1\n  while j >= 0 && xs[j] > x {\n   xs = set_at(xs, j + 1, xs[j])\n   j -= 1\n  }\n  xs = set_at(xs, j + 1, x)\n }\n s = s + xs[0] * xs[n % 6]\n xs = set_at(xs, n % 6, n * 7 % 10)\n}",
        // The largest and the least numbers.
        "var s = 0\nfor i in 9223372036854775780..9223372036854775807 {\n s = s + (i + 1) % 1000 + (i - 1) / 3 % 1000 + i % 8 + i / 16 % 10\n}",
        "for i in 9223372036854775780..9223372036854775807 {\n x = i + 1\n y = i + 2\n}\n// line 3: integer overflow",
        "var s = 0\nfor i in -20..20 {\n s = s + i / 4 + i % 4 + (i + 20) / 4 + (i + 20) % 8 + (i - 20) / 2 + (i - 20) % 2\n}",
        "var a = -9223372036854775800\nfor i in 0..40 {\n x = a / 8 + a % 8\n a = a - 1\n}\n// line 4: integer overflow",
        "var a = 9223372036854775800\nfor i in 0..40 {\n if a > 0 { x = a - 1\n  a = a + 1 }\n}\n// line 4: integer overflow",
        "var a = -9223372036854775807 - 1\nfor i in 0..40 {\n b = 1 - 2 * (i / 39)\n x = a / b + a % b\n}\n// line 4: integer overflow",
        "var s = 0\nfor i in 0..40 {\n d = 30 - i\n s = s + 100 / d + 100 % (d + 1)\n}\n// line 4: division by zero",
        "var a = 1\nfor i in 0..80 {\n if i > 2 { a = a * i }\n if a > 1000000 && i < 20 { a = a % 1000 + 1 }\n}\n// line 3: integer overflow",
        "var a = 3037000490\nfor i in 0..40 {\n x = a * a\n if a < 3037000495 { y = a * a }\n a = a + 1\n}\n// line 3: integer overflow",
        // Limits that a condition gives.
        "var s = 0\nvar a = 0\nfor i in 0..200 {\n a = (a * 31 + 17) % 101 - 50\n if a >= 0 { s = s + a / 4 + a % 4 } else { s = s + a / 4 + a % 4 }\n if a == 7 { s = s + a * a }\n if a != 7 { s = s + a - 1 }\n if 3 < a { s = s + a % 16 }\n if !(a > -3) { s = s + a % 16 }\n if a <= -1 || a > 40 { s = s + a % 2 }\n if a <= -1 && a > -40 { s = s + a / 2 }\n}",
        "var n = 0\nvar up = 0\nvar down = 60\nfor i in 0..50 {\n up = up + i % 3\n down = down - i % 2 - 1\n n = n + up / 2 + up % 4 + down / 2 + down % 4\n if i == 30 { up = -5 }\n if i == 40 { down = 9 }\n}",
        "var s = 0\nvar i = 0\nwhile i < 40 {\n i += 1\n if i % 2 == 0 { continue }\n s += (i - 1) / 2 + (i - 1) % 2\n}\ns += i / 2",
        "var a = 0\nfor i in 0..40 {\n x = a * 900000000000000000\n a = a + 1\n}\n// line 3: integer overflow",
        "var a = 10\nfor i in 0..40 {\n x = a * 900000000000000000\n a = a - (i - 20)\n}\n// line 3: integer overflow",
        "var a = 5000000000000000000\nfor i in 0..40 {\n x = a * 2\n a = i % 3\n}\n// line 3: integer overflow",
        "var b = 0\nfor i in 0..40 {\n x = b * 2400000000000000000\n for k in 0..5 { b = k }\n}\n// line 3: integer overflow",
        "var a = 10\nvar s = 0\nfor i in 0..40 {\n s = s + a / 4 + a % 4\n a = a + (i - 20)\n}",
        "var s = 0\nfor i in 0..40 {\n a = i / (0 - 3)\n s = s + a / 4 + a % 4\n}",
        "for i in 0..40 { if i <= 4 {\n x = i * 3000000000000000000\n} }\n// line 2: integer overflow",
        "for i in -20..20 { if i >= -4 {\n if i < 0 { x = i * 3000000000000000000 }\n} }\n// line 2: integer overflow",
        "for i in 0..40 { if 3 < i {\n x = i * 3000000000000000000\n} }\n// line 2: integer overflow",
        "var s = 0\nfor i in -20..20 {\n if !(i >= 0) { s = s + i / 4 + i % 4 }\n if !(i < 0) { s = s + i / 4 + i % 4 }\n}",
        "var s = 0\nfor i in 0..40 {\n var a = -20 - i % 3\n while a < 0 {\n  a = a + 3\n  if a % 5 == 0 { break }\n }\n s = s + a / 4 + a % 4\n}",
        "var a = 3\nvar s = 0\nfor i in 0..20 {\n s = s + a * 5\n for x in [1, 2, 3] {\n  s = s + a * 5 + x\n  a = (a + x) % 50\n }\n s = s + a * 5\n}",
        "var v = json_decode(\"{\\\"n\\\": 1}\")\nvar s = 0\nfor i in 0..20 {\n a: Int = v.n\n v = json_decode(\"{\\\"n\\\": \" + str(i) + \"}\")\n b: Int = v.n\n s = s + a * 100 + b\n}",
        // Functions, whose numbers are their own.
        "fn f(a, b) {\n if a * b > 50 { return a * b - 50 }\n c = a + 1\n return a * b + c * b\n}\nvar s = 0\nfor i in 0..40 {\n a = i % 9\n s = s + a * i + f(a, i) + f(i, a) + a * i\n}",
        "fn f(n: Int) -> Int {\n var a = n\n var s = 0\n for i in 0..30 {\n  s = s + a * 3\n  if i % 4 == 1 { a = a + 1 }\n  if s > 400 { return s - a * 3 }\n }\n return s + a * 3\n}\nvar s = 0\nfor i in 0..40 { s = s + f(i) }",
        "var s = 0.0\nfor i in 1..40 {\n x = i * 0.5\n s = s + sqrt(x) * sqrt(x) + sin(x) * sin(x) + pow(x, 1.5) - pow(x, 1.5) / 2\n k = int(x)\n s = s + int(x) * k + round(x) - round(x) / 2 + abs(0 - x)\n}",
    ];
    cases.map(String::from).into()
}
#[test]
fn numbers_by_hand() {
    for src in numbers() {
        by_hand(&src)
    }
}
/// Runs a program whose error is in its last line, if it has one, and then the same in a loop:
/// code knows nothing about the variables around it, and more about its own.
fn by_hand(src: &str) {
    let error = src.split_once("// ").map_or("", |(_, e)| e);
    let (all, made) = agree(src);
    assert_eq!(all[0], error, "{src}");
    assert!(made[0] > 0, "{src}");
    if ["fn ", "struct "].iter().any(|s| src.contains(s)) {
        return;
    }
    let src = format!("for turn in 0..2 {{\n{src}\n}}");
    let error = error.strip_prefix("line ").and_then(|e| e.split_once(':'));
    let error = error.map_or(String::new(), |(line, what)| {
        let line: usize = line.parse().expect("a line");
        format!("line {}:{what}", line + 1)
    });
    let (all, _) = agree(&src);
    assert_eq!(all[0], error, "{src}")
}
/// Loops over the elements of arrays that are in other arrays or in structs.
pub fn grids() -> Vec<String> {
    let start = "var g = []\nfor y in 0..5 {\n var row = []\n for x in 0..6 { row = push(row, (y * 5 + x) % 7) }\n g = push(g, row)\n}\nvar s = 0\n";
    // What fails has a line that says so.
    let cases = [
        // Only reading, with neighbours.
        "GRID for y in 1..4 { for x in 1..5 {\n s = s + g[y - 1][x] * g[y + 1][x] - g[y][x - 1] + g[y][x + 1] * g[0][x]\n} }",
        "GRID for y in 0..5 { for x in 0..6 { for k in 0..5 { s = (s + g[y][x] * g[k][5 - x]) % 1000 } } }",
        "GRID var x = 0\nfor y in 0..5 {\n x = 0\n while x < len(g[y]) && g[y][x] != 3 { x += 1 }\n s = s * 7 + x\n}",
        "struct M { w: Int, cells: Array<Int> }\nvar m = M(3, [1, 2, 3, 4, 5, 6, 7, 8, 9])\nvar s = 0\nfor y in 0..3 { for x in 0..3 {\n s = s + m.cells[y * m.w + x] * m.cells[x * m.w + y]\n if s % 5 == 0 { m = M(m.w, set_at(m.cells, x, s % 10)) }\n} }",
        "struct A { rows: Array }\nstruct B { a: A }\nb = B(A([[1.5, 2.5], [3.5]]))\nvar s = 0.0\nfor i in 0..20 { for x in 0..2 { s = s + b.a.rows[0][x] - b.a.rows[1][0] } }",
        "c = [[[1, 2], [3, 4]], [[5, 6], [7, 8]]]\nvar s = 0\nfor z in 0..2 { for y in 0..2 { for x in 0..2 { s = s * 3 + c[z][y][x] - c[1 - z][x][y] } } }",
        "c = [[[1, 2], [3, 4]], [[5, 6], [7, 8]]]\nvar s = 0\nfor plane in c { for y in 0..2 { for x in 0..2 { s = s * 3 + plane[y][x] } } }",
        "g = [[\"a\", \"b\"], [\"b\", \"c\"]]\nvar s = \"\"\nfor y in 0..2 { for i in 0..9 { if g[y][i % 2] == \"b\" { s = s + g[1 - y][i % 2] } } }",
        "g = [[true, false], [false, true]]\nvar s = 0\nfor y in 0..2 { for i in 0..9 { if !g[y][i % 2] && g[1 - y][i % 2] { s = s + i } } }",
        // Nothing happens before the program needs it, and errors come in their order.
        "GRID for y in 0..5 { for x in 0..y - y { s = s + g[99][x] } }",
        "GRID for y in 0..9 { for x in 0..6 { if y < 5 { s = s + g[y][x] } } }",
        "GRID for y in 0..9 { for x in 0..6 { s = s + g[y][x] } }\n// line 8: index out of bounds",
        "GRID for y in 0..6 { for x in 0..6 { s = s + g[y][x / (5 - y)] } }\n// line 8: index out of bounds",
        "GRID for y in 0..5 { for x in 0..6 { s = s + g[y][x / (4 - y)] } }\n// line 8: division by zero",
        "GRID for y in 0..5 { for x in 0..7 { s = s + g[y][x] } }\n// line 8: index out of bounds",
        "GRID k = 9223372036854775804\nfor y in 0..5 { for x in 0..3 { if y < 3 { s = s + g[(k + y) % 5][x] } } }",
        "GRID k = 9223372036854775804\nfor y in 0..5 { for x in 0..3 {\n s = s + 1\n s = s + g[(k + y) % 5][x]\n} }\n// line 11: integer overflow",
        "GRID for y in 0..5 { for x in 0..6 {\n r = attempt(g[y + x][x * 2])\n if r.ok { s = s * 3 + r.value }\n} }",
        "g = [[], [1], [1, 2]]\nvar s = 0\nfor y in 0..3 { for i in 0..20 { if i % 4 < len(g[y]) { s = s + g[y][i % 4] } } }",
        "g = [[1, 2], []]\nvar s = 0\nfor y in 0..2 { for i in 0..20 { s = s + g[y][i % 2] } }\n// line 3: index out of bounds",
        // One element changes, in an array that is nobody else's.
        "GRID for y in 0..5 { for x in 0..6 { g = set_at(g, y, set_at(g[y], x, g[y][x] * 2 + g[4 - y][x])) } }",
        "GRID for y in 1..5 { for x in 1..6 {\n if g[y][x] == g[y - 1][x - 1] { g = set_at(g, y, set_at(g[y], x, g[y - 1][x - 1] + 1)) } else {\n  var best = g[y - 1][x]\n  if g[y][x - 1] > best { best = g[y][x - 1] }\n  g = set_at(g, y, set_at(g[y], x, best))\n }\n} }",
        "GRID ys = [0, 3, 1, 4, 3, 0]\nfor i in 0..30 { g = set_at(g, ys[i % 6], set_at(g[ys[i % 6]], i % 5, i + g[ys[i % 6]][0])) }",
        "var g = [[\"a\", \"b\"], [\"b\", \"c\"]]\nfor y in 0..2 { for i in 0..9 { g = set_at(g, y, set_at(g[y], i % 2, g[1 - y][i % 2] + str(i))) } }",
        "var g = [[[1], [2]], [[3], [4]]]\nfor y in 0..2 { for i in 0..9 { g = set_at(g, y, set_at(g[y], i % 2, [i, len(g[1 - y][i % 2])])) } }",
        "var g = [[[1], [2]], [[3], [4]]]\nfor y in 0..2 { for i in 0..9 { g = set_at(g, y, set_at(g[y], i % 2, g[1 - y][i % 2])) } }",
        "var c = [[[1, 2], [3, 4]], [[5, 6], [7, 8]]]\nfor z in 0..2 { for y in 0..2 { for i in 0..9 {\n c = set_at(c, z, set_at(c[z], y, set_at(c[z][y], i % 2, c[1 - z][y][i % 2] + i)))\n} } }",
        "GRID for y in 0..5 { for x in 0..7 { g = set_at(g, y, set_at(g[y], x, 1)) } }\n// line 8: index out of bounds",
        "GRID for y in 0..6 { for x in 0..6 { g = set_at(g, y, set_at(g[y], x / (5 - y), 1)) } }\n// line 8: index out of bounds",
        "GRID for y in 0..5 { for x in 0..6 { g = set_at(g, y, set_at(g[y], x, 7 / (4 - y))) } }\n// line 8: division by zero",
        // Others have the whole array, or one of those in it.
        "GRID first = g\nfor y in 0..5 { for x in 0..6 { g = set_at(g, y, set_at(g[y], x, first[y][x] + g[y][5 - x])) } }",
        "GRID var old = g\nfor y in 0..5 { for x in 0..6 {\n g = set_at(g, y, set_at(g[y], x, old[y][5 - x] + 1))\n if x == y { old = g }\n} }",
        "GRID first = g[2]\nvar all = []\nfor y in 0..5 { for x in 0..6 {\n g = set_at(g, y, set_at(g[y], x, first[x] + g[2][x]))\n if x == 3 { all = push(all, g[y]) }\n} }",
        "row = [1, 2, 3]\nvar g = [row, row, row]\nfor y in 0..3 { for x in 0..3 { g = set_at(g, y, set_at(g[y], x, y * 3 + g[2 - y][x])) } }",
        "GRID for y in 0..5 { for x in 0..6 {\n g = set_at(g, y, set_at(g[y], x, g[y][x] + 1))\n if x == 2 { g = set_at(g, 4 - y, g[y]) }\n} }",
        "GRID for y in 0..5 {\n k = (y * 2) % 5\n for x in 0..6 {\n  g = set_at(g, y, set_at(g[y], x, g[k][x] + 1))\n  g = set_at(g, k, set_at(g[k], x, g[y][5 - x] + 1))\n }\n}",
        "GRID for y in 0..5 { for x in 0..6 {\n if x == 4 { g = set_at(g, y, push(g[y], x)) }\n g = set_at(g, y, set_at(g[y], x, g[y][len(g[y]) - 1]))\n} }",
        "GRID for y in 0..5 { for x in 0..6 {\n if x == 4 { g = push(g, g[y]) }\n g = set_at(g, len(g) - 1, set_at(g[len(g) - 1], x, g[y][x] - 1))\n} }",
        "GRID for y in 0..5 { for x in 0..6 {\n var row = g[y]\n row = set_at(row, x, g[4 - y][x] + 1)\n g = set_at(g, y, row)\n s = s + g[y][x]\n if x % 2 == 0 { row = set_at(row, 0, 99) }\n} }",
        "GRID for row in g { for x in 0..6 {\n g = set_at(g, x % 5, set_at(g[x % 5], x, row[x] + g[x % 5][0]))\n s = s + row[x]\n} }",
        "GRID for y in 0..5 { for x in 0..6 {\n if x == 3 { continue }\n if x + y == 8 { break }\n g = set_at(g, y, set_at(g[y], x, 0))\n s = s + g[y][5 - x]\n} }",
        // The loop changes what was known before it, or needs its own number to find the array.
        "GRID for y in 0..5 {\n s = s + g[y][2]\n for x in 0..6 {\n  s = s * 3 % 1000 + g[y][2]\n  g = set_at(g, y, set_at(g[y], 2, s % 10 + x))\n }\n}",
        "GRID for y in [0, 3, 1, 4, 3, 0] { for x in 0..6 { s = s * 3 % 1000 + g[y][x] } }",
        "GRID for y in [0, 3, 1, 4, 3, 0] { for x in 0..6 {\n g = set_at(g, y, set_at(g[y], x, s % 7 + x))\n s = s * 3 % 1000 + g[y][x]\n} }",
        // The array comes from another place than where the new one goes.
        "GRID for y in 0..5 { for x in 0..6 {\n g = set_at(g, y, set_at(g[4 - y], x, s % 7 + x))\n s = s + g[y][x] * g[4 - y][5 - x]\n} }",
        // The number of the array is too large, but what is left of it would be a good one.
        "GRID k = 9223372036854775807\nfor y in 0..5 { for x in 0..3 { s = s + g[(k + y * 4) % 5][x] } }\n// line 9: integer overflow",
        "GRID k = 9223372036854775807\nfor y in 0..5 { for x in 0..3 { if y != 1 && y != 2 && y != 3 && y != 4 { s = s + g[(k + y * 4) % 5][x] } } }",
        // There is no such array, and nothing else can go wrong.
        "GRID for y in 0..6 { for x in 0..6 { g = set_at(g, y, set_at(g[y], x, 1)) } }\n// line 8: index out of bounds",
        "GRID for y in 0..6 { for x in 0..6 { g = set_at(g, 3 - y, set_at(g[3 - y], x, x)) } }\n// line 8: index out of bounds",
        "var g = [[1.0, 2.0], [3.0, 4.0]]\nfor y in 0..3 { for x in 0..2 { g = set_at(g, y, set_at(g[y], x, 1.0 / (2.0 - y))) } }\n// line 2: index out of bounds",
        "var g = [[1.0, 2.0], [3.0, 4.0], [5.0, 6.0]]\nfor y in 0..3 { for x in 0..2 { g = set_at(g, y, set_at(g[y], x, 1.0 / (2.0 - y))) } }\n// line 2: division by zero",
        // Both the array and what comes after it are wrong.
        "GRID k = 9223372036854775807\nfor y in 5..6 { for x in 1..3 { s = s + g[y][k + x] } }\n// line 9: index out of bounds",
        "GRID k = 9223372036854775807\nfor y in 5..6 { for x in 1..3 { g = set_at(g, y, set_at(g[y], (k + x) % 6, 1)) } }\n// line 9: index out of bounds",
        "GRID k = 9223372036854775807\nfor y in 5..6 { for x in 1..3 { g = set_at(g, y, set_at(g[y], k + x, 1)) } }\n// line 9: index out of bounds",
        "GRID k = 9223372036854775807\nfor y in 4..5 { for x in 1..3 { g = set_at(g, y, set_at(g[y], 0, k + x)) } }\n// line 9: integer overflow",
        "GRID for i in 0..6 {\n y = (i * 2) % 6 + 1\n g = set_at(g, y, set_at(g[y], 0, 6 / (5 - y)))\n}\n// line 10: index out of bounds",
        // More arrays than there are registers for, and somebody gets the first one.
        "var g = []\nfor y in 0..10 { g = push(g, [y, y + 1, y + 2]) }\nvar all = []\nfor i in 0..20 {\n g = set_at(g, 0, set_at(g[0], i % 3, i))\n g = set_at(g, 1, set_at(g[1], i % 3, g[0][0]))\n g = set_at(g, 2, set_at(g[2], i % 3, g[1][1]))\n g = set_at(g, 3, set_at(g[3], i % 3, g[2][2]))\n g = set_at(g, 4, set_at(g[4], i % 3, g[3][0]))\n g = set_at(g, 5, set_at(g[5], i % 3, g[4][1]))\n g = set_at(g, 6, set_at(g[6], i % 3, g[5][2]))\n g = set_at(g, 7, set_at(g[7], i % 3, g[6][0]))\n g = set_at(g, 8, set_at(g[8], i % 3, g[7][1]))\n g = set_at(g, 9, set_at(g[9], i % 3, g[8][2]))\n if i % 2 == 0 { all = push(all, g[0]) }\n}",
        // The arrays store their numbers in other ways.
        "fn mix(a: Array<Int>, b: Array<Int>, c: Array<Int>) {\n var g = [a, b, c]\n for y in 0..3 { for x in 0..3 { g = set_at(g, y, set_at(g[y], x, g[2 - y][x] * 2 + g[y][2 - x])) } }\n return g\n}\ngaps = json_decode(\"[1, 2, null]\")\nvar s = []\nfor i in 0..5 { s = push(s, mix(set_at(gaps, 2, i), [i, 2, 3], set_at(json_decode(\"[4, 5, true]\"), 2, 6))) }",
        "fn mix(a: Array<Float64>, b: Array<Float64>) {\n var g = [a, b]\n for y in 0..2 { for x in 0..3 { g = set_at(g, y, set_at(g[y], x, g[1 - y][x] * 0.5 + g[y][2 - x])) } }\n return g\n}\ngaps = json_decode(\"[1.5, 2.5, null]\")\nvar s = []\nfor i in 0..5 { s = push(s, mix(set_at(gaps, 2, i * 0.5), [i * 1.0, 2.5, 3.5])) }",
        // Functions that look at it, keep a part of it or change it.
        "GRID fn cell(g, y, x) { return g[y][x] }\nfor y in 0..5 { for x in 0..6 { g = set_at(g, y, set_at(g[y], x, cell(g, 4 - y, x) + g[y][x])) } }",
        "GRID fn part(g, y) { return g[y] }\nvar all = []\nfor y in 0..5 { for x in 0..6 {\n row = part(g, y)\n g = set_at(g, y, set_at(g[y], x, row[5 - x] + 1))\n if x == 2 { all = push(all, row) }\n s = s + row[x]\n} }",
        "GRID fn sums(g) {\n var all = []\n for y in 0..len(g) {\n  var t = 0\n  for x in 0..len(g[y]) { t = t + g[y][x] }\n  all = push(all, t)\n }\n return all\n}\nfor y in 0..5 { for x in 0..3 {\n t = sums(g)\n g = set_at(g, y, set_at(g[y], x, t[y] % 10))\n} }",
        "GRID fn next(g) {\n var v = g\n for y in 0..len(g) { for x in 0..len(g[y]) { v = set_at(v, y, set_at(v[y], x, g[y][len(g[y]) - 1 - x] + v[0][x])) } }\n return v\n}\nold = g\nfor i in 0..5 { g = next(g) }",
        "fn table(n) {\n var g = []\n for y in 0..n {\n  var row = []\n  for x in 0..n { row = push(row, 0.5) }\n  g = push(g, row)\n }\n for y in 1..n { for x in 1..n { g = set_at(g, y, set_at(g[y], x, g[y - 1][x] + g[y][x - 1] * 0.5)) } }\n return g\n}\nvar s = []\nfor i in 0..5 { s = push(s, table(i + 2)) }",
    ];
    cases.map(|src| src.replace("GRID ", start)).into()
}
#[test]
fn grids_by_hand() {
    for src in grids() {
        by_hand(&src)
    }
}
/// The program with `xs[i] = x` wherever it says `xs = set_at(xs, i, x)`, and the same for
/// `put` and for arrays inside of others.
fn with_brackets(src: &str) -> String {
    /// The arguments of a call that starts after its bracket, and what comes after it.
    fn arguments(s: &str) -> Option<(Vec<&str>, &str)> {
        let (mut all, mut from, mut depth, mut quoted) = (vec![], 0, 0, false);
        let mut before = ' ';
        for (i, c) in s.char_indices() {
            match c {
                '"' if before != '\\' => quoted = !quoted,
                _ if quoted => (),
                '(' | '[' | '{' => depth += 1,
                ')' if depth == 0 => {
                    all.push(s[from..i].trim());
                    return Some((all, &s[i + 1..]));
                }
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    all.push(s[from..i].trim());
                    from = i + 1
                }
                '\n' => return None,
                _ => (),
            }
            before = c
        }
        None
    }
    /// What the value of `target` changes in it, as another statement, and what follows.
    fn change<'s>(target: &str, value: &'s str) -> Option<(String, &'s str)> {
        let call = ["set_at(", "put("]
            .iter()
            .find_map(|f| value.strip_prefix(f));
        let (args, rest) = arguments(call?)?;
        let [old, at, x] = args.as_slice() else {
            return None;
        };
        if *old != target {
            return None;
        }
        let place = format!("{target}[{at}]");
        Some(match change(&place, x) {
            Some((inside, "")) => (inside, rest),
            _ => (format!("{place} = {x}"), rest),
        })
    }
    let (mut out, mut from) = (String::new(), 0);
    while let Some(at) = src[from..].find(" = ").map(|at| from + at) {
        let start = src[..at].rfind(|c: char| c != '_' && !c.is_alphanumeric());
        let start = start.map_or(0, |i| i + 1).max(from);
        out += &src[from..start];
        (from, _) = match change(&src[start..at], &src[at + 3..]) {
            Some((new, rest)) => {
                out += &new;
                (src.len() - rest.len(), ())
            }
            None => {
                out += &src[start..at + 3];
                (at + 3, ())
            }
        }
    }
    out + &src[from..]
}
#[test]
fn brackets_by_hand() {
    let short = with_brackets(
        "g = set_at(g, y, set_at(g[y], (x + 1) % 2, f(\"a)\", [1]))) }\nd = put(d, \"k\", put(e, 1, 2))\nv = push(v, 1)",
    );
    let want = "g[y][(x + 1) % 2] = f(\"a)\", [1]) }\nd[\"k\"] = put(e, 1, 2)\nv = push(v, 1)";
    assert_eq!(short, want);
    let mut changed = 0;
    for src in grids() {
        let short = with_brackets(&src);
        changed += usize::from(short != src);
        by_hand(&short)
    }
    assert!(changed > 30, "{changed}");
    for src in [
        // The place is worked out once, whatever it is.
        "var n = [0, 0, 0]\nfor i in 0..60 {\n n[int(random() * 3.0)] += 1\n n[i * i % 3] *= 2\n n[len(str(i))] -= n[0] % 7\n}",
        "fn to(i) { return i * 7 % 3 }\nvar g = [[1, 2, 3], [4, 5, 6], [7, 8, 9]]\nfor i in 0..60 {\n g[to(i)][to(i + 1)] += i\n g[to(i)][to(i)] = g[to(i + 1)][0] % 100\n}",
        "var d = {}\nfor i in 0..60 {\n k = str(i * i % 7)\n if has(d, k) { d[k] += i } else { d[k] = 0 }\n}",
        "var d = {\"a\": [1, 2], \"b\": [3, 4]}\nfor i in 0..60 {\n d[\"a\"][i % 2] += d[\"b\"][0]\n d[\"b\"][i % 2] = d.a[1] % 50\n}",
        "var s = [\"\", \"x\"]\nfor i in 0..60 { s[i % 2] += str(i) }",
        "var g = [[[1, 2], [3, 4]], [[5, 6], [7, 8]]]\nfor i in 0..60 {\n g[i % 2][i / 2 % 2][i / 4 % 2] += i\n g[1][i % 2] = [i, i + 1]\n}",
        // The program says nothing about what it changes.
        "fn put_in(all, k, x) {\n var v = all\n v[k] = x\n return v\n}\nvar xs = [1, 2]\nvar d = {}\nfor i in 0..40 {\n xs = put_in(xs, i % 2, i)\n d = put_in(d, str(i % 5), i)\n}",
        "var all = [[1, 2], {\"a\": 1}]\nks = [1, \"a\"]\nfor i in 0..40 { all[i % 2][ks[i % 2]] = i }",
        "fn first(v) {\n var w = v\n w[0] = 5\n return w\n}\nvar s = 0\nall = [[1], [2], {\"a\": 1}]\nfor i in 0..3 { s = s + first(all[i])[0] }\n// line 3: invalid arguments to set_at",
        "fn first(v, k) {\n var w = v\n w[k] = 5\n return w\n}\nall = [[1], {\"a\": 1}, \"abc\"]\nks = [0, \"a\", \"b\"]\nvar s = \"\"\nfor i in 0..3 { s = s + str(first(all[i], ks[i])) }\n// line 3: invalid arguments to put",
        "var xs = [1, 2, 3]\nfor i in 0..9 { xs[i] += 1 }\n// line 2: index out of bounds",
        "var xs = [1, 2, 3]\nfor i in 0..9 { xs[2 - i] = 1 }\n// line 2: index out of bounds",
        "var d = {\"a\": 1}\nfor i in 0..9 { d[\"a\" + str(i)] += 1 }\n// line 2: missing key a0",
        "var xs = [9223372036854775800]\nfor i in 0..9 { xs[0] += i }\n// line 2: integer overflow",
        // The functions for all values.
        "var xs = []\nfor i in 0..50 {\n xs = push(xs, i * 7 % 11)\n if i % 5 == 0 { xs = sort(xs) }\n}\nlow = min(xs)\nhigh = max(xs)",
        "var a = 0\nvar b = 0.0\nvar c = \"\"\nfor i in 0..60 {\n a = max(a, i * 17 % 41) + min(i, 3)\n b = min(max(b, i * 0.5), 9.5)\n c = max(c, str(i), \"3\")\n}",
        "var s = 0\nfor i in 1..40 {\n xs = [i % 7, i % 5, i % 3]\n s = s + max(xs) * min(xs) + sort(xs)[1]\n ys = sort([0.5, i, i * 0.25])\n s = s + len(str(ys)) + len(str(max(i, 2.5)))\n}",
        "var d = {}\nvar s = \"\"\nvar t = 0\nfor i in 0..40 {\n d[str(i * 7 % 13)] = i\n for k in keys(d) { s = k + str(d[k]) }\n for x in values(d) { t = t + x }\n}",
        "xs = [1, \"a\", 2.5]\nvar s = 0\nfor i in 0..3 { s = s + max(xs[i], i) }\n// line 3: max cannot compare Int with String",
        "all = [[1], []]\nvar s = 0\nfor i in 0..2 { s = s + min(all[i]) }\n// line 3: min of an empty Array",
        // A program's own function wins.
        "fn max(a, b) { return a * 10 + b }\nfn keys(n) { return n + 1 }\nvar s = 0\nfor i in 0..40 { s = (max(s, i) + keys(i)) % 1000 }",
    ] {
        by_hand(src)
    }
}
/// Short functions, which are written out in place of their calls.
pub fn calls() -> Vec<String> {
    // What fails has a line that says so.
    let cases = [
        // Numbers in and out, one inside of the other, and several ways to end.
        "fn a(x) { return x * 2 + 1 }\nfn b(x, y) { return a(x) - a(y) * a(x + y) }\nvar s = 0\nfor i in 0..40 { s = (s + b(i, s % 7) + a(b(i, 1))) % 10007 }",
        "fn sign(x) {\n if x < 0 { return 0 - 1 }\n if x == 0 { return 0 }\n return 1\n}\nvar s = 0\nfor i in 0..40 { s = s * 2 % 1000 + sign(i % 7 - 3) * sign(sign(i) - 1) }",
        "fn mid(a, b, c) {\n var x = a\n var y = b\n if y < x {\n  x = b\n  y = a\n }\n if c < x { return x }\n if c > y { return y }\n return c\n}\nvar s = 0.0\nfor i in 0..40 { s = s + mid(i * 0.5, 10.0 - i, s) + mid(s, s, i * 1.0) }",
        "fn half(x: Float64) -> Float64 = x / 2\nvar s = 1.0\nfor i in 0..40 { s = half(s) + half(half(i * 1.0)) }",
        "fn nothing(x) { y = x + 1 }\nvar s = 0\nfor i in 0..40 {\n nothing(i)\n s = s + 1\n}",
        "fn some(x) { if x > 3 { return x } }\nvar s = []\nfor i in 0..9 { s = push(s, some(i)) }",
        // A variable has the same name inside and around, and changes there or here.
        "fn f(x) {\n var i = x\n var s = 1\n i = i + s\n s = s * i\n return s - i + x\n}\nvar s = 0\nfor i in 0..40 {\n s = s + f(i) * f(s % 5)\n s = s % 999\n}",
        // Only yes or no.
        "fn odd(x) { return x % 2 == 1 }\nfn both(a, b) { return odd(a) && odd(b) }\nfn one(a, b) { return !both(a, b) && (odd(a) || odd(b)) }\nvar s = 0\nfor i in 0..40 {\n if both(i, i / 2) { s = s + 1 }\n if one(i, i / 3) || i == 4 { s = s + 100 } else { s = s - 1 }\n t = one(i, s)\n if t && !odd(i) { s = s * 2 }\n while !odd(s) && s > 9 { s = s / 2 }\n}",
        "fn ok(x) {\n if x < 3 { return true }\n if x > 30 { return false }\n y = x * x % 7\n return y > 2\n}\nvar s = 0\nfor i in 0..40 {\n if ok(i) { s = s + i }\n if !ok(i + 1) && ok(i + 2) { s = s + 1000 }\n while ok(s) { s = s + 1 }\n}",
        "fn has_it(t: String, c) {\n u = t + c\n if len(u) > 9 { return false }\n v = c + u\n return t == c || v == \"aba\" || len(v) > 5\n}\nvar t = \"b\"\nvar s = 0\nfor i in 0..40 {\n if has_it(t, \"a\") { s = s + 1 } else { t = t + \"b\" }\n if len(t) > 12 || has_it(str(i), t) { t = \"b\" }\n}",
        "fn there(d, k) { return has(d, k) && d[k] > 2 }\nvar d = {\"a\": 1}\nvar s = 0\nfor i in 0..20 { if there(d, str(i % 5)) { s = s + d[str(i % 5)] } else { d = put(d, str(i % 5), i) } }",
        "fn cut(a, b) { return a / b > 1 }\nvar s = 0\nfor i in 0..40 { if cut(100, 30 - i) { s = s + 1 } }\n// line 1: division by zero",
        // Errors inside, in the arguments, and after the call.
        "fn get(xs, i) { return xs[i] }\nxs = [1, 2, 3]\nvar s = 0\nfor i in 0..9 {\n s = s + get(xs, i)\n}\n// line 1: index out of bounds",
        "fn get(xs, i) { return xs[i] }\nfn two(xs, i) {\n a = get(xs, i)\n return a + get(xs, i + 1)\n}\nxs = [1, 2, 3]\nvar s = 0\nfor i in 0..9 { s = s + two(xs, i) }\n// line 1: index out of bounds",
        "fn get(xs, i) { return xs[i] }\nxs = [1, 2, 3]\nvar s = 0\nfor i in 0..9 {\n s = s +\n  get(xs, 6 / (2 - i) - 4)\n}\n// line 1: index out of bounds",
        "fn f(a, b) { return a * b }\nvar s = 0\nfor i in 0..9 {\n s = s + f(i, 6 / (5 - i))\n}\n// line 4: division by zero",
        "fn f(a, b) { return a * b }\nvar s = 0\nfor i in 0..9 {\n s = s + 7 / f(i - 4, 2)\n}\n// line 4: division by zero",
        "fn f(x) { return 9223372036854775800 + x }\nvar s = 0\nfor i in 0..40 { s = f(i) }\n// line 1: integer overflow",
        "fn f(t, i) {\n u = t + \"b\"\n v = [u, t]\n return len(v[i]) + len(t[i])\n}\nvar s = 0\nfor i in 0..9 { s = s + f(\"a\" + str(i), i) }\n// line 4: index out of bounds",
        // The same, but the program goes on.
        "fn f(x) { return 6 / x }\nfn g(x) {\n r = attempt(f(x) + f(x - 1))\n if r.ok { return r.value }\n return 0 - 1\n}\nvar s = []\nfor i in 0..5 {\n s = push(s, g(i))\n s = push(s, attempt(f(i)))\n s = push(s, attempt(f(f(i + 1) - 2)))\n}",
        "fn f(t, x) {\n u = t + str(x)\n return u + str(6 / x)\n}\nvar s = []\nfor i in 0..5 {\n s = push(s, attempt(f(\"a\", i)))\n s = push(s, attempt(f(f(\"b\", 1), i % 2)))\n}",
        // As deep as it goes, with short functions at each place on the way.
        "fn last(x) { return x + 1 }\nfn far(x) { return last(x) * 2 }\nfn down(n) {\n if n == 0 { return far(1) }\n return down(n - 1) + last(n)\n}\nvar t = []\nfor i in 120..135 { t = push(t, attempt(down(i))) }",
        "fn last(x) { return x + 1 }\nfn far(x) { return last(x) * 2 }\nfn down(n) {\n if n == 0 { return 0 }\n a = far(n)\n if n < 3 { return a + down(n - 1) }\n return down(n - 1) + last(n) + a\n}\nvar t = []\nfor i in 120..135 { t = push(t, attempt(down(i))) }",
        "fn a(n) {\n if n == 0 { return 0 }\n return b(n - 1) + 1\n}\nfn b(n) {\n if n == 0 { return 1 }\n return a(n - 1) * 2 % 1000\n}\nvar t = []\nfor i in 120..135 { t = push(t, attempt(a(i) + b(i / 2))) }",
        // Values with owners go in: lent, given away, or both.
        "fn add(xs, x) { return push(xs, x) }\nvar xs = []\nvar old = xs\nfor i in 0..40 {\n xs = add(xs, i)\n if i % 9 == 4 { old = xs }\n}",
        "fn swap(xs, i, j) {\n t = xs[i]\n ys = set_at(xs, i, xs[j])\n return set_at(ys, j, t)\n}\nvar xs = [\"a\", \"b\", \"c\", \"d\"]\nvar all = []\nfor i in 0..40 {\n xs = swap(xs, i % 4, i % 3)\n if i % 7 == 2 { all = push(all, xs) }\n}",
        "fn both(a, b) { return push(a, len(b)) }\nvar xs = [1]\nfor i in 0..20 {\n xs = both(xs, xs)\n ys = both(xs, both(xs, xs))\n xs = both(ys, [i, i])\n}",
        "fn same(a) { return a }\nfn first(a, b) { return a }\nvar xs = [[1], [2]]\nvar s = []\nfor i in 0..20 {\n s = push(s, same(xs[i % 2]))\n xs = set_at(xs, i % 2, first([i], s))\n s = same(same(s))\n}",
        "fn pick(a, b, x) {\n if x > 2 { return a }\n if x < 1 { return a + b }\n return b\n}\nvar s = \"x\"\nfor i in 0..40 {\n s = pick(s, str(i), i % 5)\n s = pick(pick(\"a\", s, i % 4), \"c\" + s, i % 3)\n if len(s) > 20 { s = \"\" }\n}",
        "fn late(xs, x) {\n ys = xs\n if x > 5 { return ys }\n zs = push(xs, x)\n if x > 3 { return zs }\n return push(zs, len(ys))\n}\nvar xs = [0]\nfor i in 0..40 {\n xs = late(xs, i % 8)\n if len(xs) > 9 { xs = [i] }\n}",
        "fn keep(a, b) { return [a, b, a] }\nvar xs = [1, 2, 3]\nvar s = []\nfor i in 0..20 {\n s = keep(xs, xs)\n xs = set_at(xs, i % 3, s[1][0] + 1)\n}",
        "fn name(i) {\n if i % 3 == 0 { return \"zero\" }\n if i % 3 == 1 { return \"one\" }\n return \"two\" + str(i)\n}\nvar d = {}\nfor i in 0..40 {\n k = name(i)\n if has(d, k) { d = put(d, k, d[k] + 1) } else { d = put(d, name(i), 1) }\n}",
        // The array around the call has a view, and changes between two calls.
        "fn cell(g, w, x, y) {\n if x < 0 || y < 0 || x >= w || y * w + x >= len(g) { return 0 }\n return g[y * w + x]\n}\nvar g = [1, 0, 1, 1, 0, 1, 0, 0, 1]\nvar s = 0\nfor i in 0..40 {\n x = i % 5 - 1\n y = i % 4 - 1\n s = s * 3 % 1000 + cell(g, 3, x, y) + cell(g, 3, y, x)\n g = set_at(g, i % 9, cell(g, 3, y, x) + 1 - g[(i + 1) % 9])\n s = s + cell(g, 3, x, y)\n if i % 11 == 3 { g = push(g, i) }\n s = s + cell(g, 3, i % 3, 3)\n if i % 13 == 5 { g = slice(g, 0, 9) }\n}",
        "fn at_end(xs, k) { return xs[len(xs) - 1 - k] + xs[0] * xs[k] - xs[k] }\nvar xs = [0.5, 1.5, 2.5]\nvar old = xs\nfor i in 0..40 {\n xs = set_at(xs, i % 3, at_end(xs, i % 3) / 2)\n if i % 5 == 1 { old = xs }\n xs = push(xs, at_end(old, 1))\n if len(xs) > 8 { xs = slice(xs, 3, 8) }\n}",
        "fn put_in(xs, i, x) {\n var ys = xs\n ys = set_at(ys, i, x)\n ys = set_at(ys, i + 1, x + ys[i])\n ys = push(ys, xs[i])\n return ys\n}\nvar xs = [1, 2, 3]\nvar old = xs\nfor i in 0..20 {\n xs = put_in(xs, i % 2, i)\n if i % 4 == 3 { old = xs }\n xs = put_in(put_in(xs, 0, old[1]), 1, len(old))\n}",
        "fn both(a, b, i) { return a[i % len(a)] * b[i % len(b)] }\nxs = [1, 2, 3]\nys = [4, 5]\nvar s = 0\nfor x in xs { for i in 0..9 { s = s + both(xs, ys, i) * both(ys, xs, x) - both(ys, ys, i) } }",
        "fn cell(g, y, x) { return g[y][x] }\nfn around(g, y, x) { return cell(g, y - 1, x) + cell(g, y + 1, x) - cell(g, y, x - 1) * cell(g, y, x + 1) }\nvar g = [[1, 2, 3, 4], [5, 6, 7, 8], [9, 1, 2, 3], [4, 5, 6, 7]]\nfor turn in 0..3 { for y in 1..3 { for x in 1..3 { g = set_at(g, y, set_at(g[y], x, around(g, y, x) % 100)) } } }",
        // Structs and Dicts.
        "struct P { x: Float64, y: Float64 }\nfn plus(a, b) { return P(a.x + b.x, a.y + b.y) }\nfn times(a, k) { return P(a.x * k, a.y * k) }\nfn size(a) { return a.x * a.x + a.y * a.y }\nvar p = P(1.0, 2.0)\nvar s = 0.0\nfor i in 0..40 {\n p = plus(times(p, 0.5), P(i * 1.0, 1.0))\n if size(p) > 100.0 { p = times(plus(p, p), 0.1) }\n s = s + size(p)\n}",
        "struct T { name: String, all: Array }\nfn more(t, x) { return T(t.name + str(x), push(t.all, x)) }\nfn new_name(t) { return t.name }\nvar t = T(\"a\", [])\nvar s = []\nfor i in 0..20 {\n t = more(t, i)\n s = push(s, new_name(t))\n if len(t.name) > 9 { t = T(new_name(more(t, 1))[0], []) }\n}",
        "fn count(d, k) {\n if has(d, k) { return put(d, k, d[k] + 1) }\n return put(d, k, 1)\n}\nvar d = {}\nvar old = d\nfor i in 0..40 {\n d = count(d, str(i * i % 7))\n if i % 9 == 0 { old = d }\n}",
        // Any values, and what a parameter must be.
        "fn f(a, b) { return a + b }\nvar v = json_decode(\"[1, 2.5, 3]\")\nvar s = []\nfor i in 0..20 { s = push(s, f(v[i % 3], v[(i + 1) % 3])) }",
        "fn f(a: Int, b) { return a * b }\nvar v = json_decode(\"[1, 2, 3, 2.5]\")\nvar s = 0\nfor i in 0..20 {\n s = s + f(v[i % 4], i)\n}\n// line 5: expected Int, got Float64",
        "fn f(a: Array<Int>, i) {\n var b = a\n b = push(b, a[i])\n return b\n}\nvar v = json_decode(\"[[1, 2], [3], [4, 5, 6]]\")\nvar s = []\nfor i in 0..9 { s = push(s, f(v[i % 3], 0)) }",
        "fn f(a) -> Int { return a }\nvar v = json_decode(\"[1, 2, 3, \\\"x\\\"]\")\nvar s = 0\nfor i in 0..20 { s = s + f(v[i % 4]) }\n// line 4: expected Int, got String",
        // Loops inside, in the only call that there is.
        "fn total(xs, n) {\n var t = 0\n for x in xs {\n  if x == 5 { continue }\n  if t > n { return t - x }\n  t = t + x\n }\n return 0 - t\n}\nvar s = 0\nfor i in 0..40 { s = s + total([i, 5, 7, s % 9], 11) }",
        "fn find(xs, x) {\n var i = 0\n while i < len(xs) {\n  if xs[i] == x { return i }\n  i = i + 1\n }\n return 0 - 1\n}\nvar xs = [\"a\", \"b\"]\nfor i in 0..40 {\n k = str(i * 7 % 11)\n if find(xs, k) < 0 { xs = push(xs, k) } else { xs = push(xs, k + \"!\") }\n if len(xs) > 9 { break }\n}",
        "fn rows(n, x) {\n var g = []\n for y in 0..n {\n  var row = []\n  for z in 0..n {\n   if z == x { break }\n   row = push(row, y * z)\n  }\n  if y == x + 1 { return push(g, row) }\n  g = push(g, row)\n }\n return g\n}\nvar all = []\nfor i in 0..20 { all = rows(4, i % 5) }",
        "fn near(g, x, y) {\n var n = 0\n for a in 0 - 1..2 { for b in 0 - 1..2 {\n  if (a != 0 || b != 0) && y + a >= 0 && y + a < len(g) && x + b >= 0 && x + b < len(g[y + a]) { n = n + g[y + a][x + b] }\n } }\n return n\n}\nvar g = [[1, 0, 1], [0, 1, 1], [1, 0, 0]]\nfor turn in 0..4 {\n var next = []\n for y in 0..3 {\n  var row = []\n  for x in 0..3 { row = push(row, near(g, x, y) % 2) }\n  next = push(next, row)\n }\n g = next\n}",
        "fn sorted(xs) {\n var ys = xs\n for i in 1..len(xs) {\n  var j = i\n  while j > 0 && ys[j - 1] > ys[j] {\n   t = ys[j]\n   ys = set_at(ys, j, ys[j - 1])\n   ys = set_at(ys, j - 1, t)\n   j = j - 1\n  }\n }\n return ys\n}\nvar xs = [5, 3, 8, 1]\nvar old = xs\nfor i in 0..20 {\n xs = sorted(push(xs, i * 7 % 10))\n if i % 6 == 2 { old = xs }\n if len(xs) > 9 { xs = slice(old, 1, 5) }\n}",
        "fn deep(n) {\n for i in 0..n { for k in 0..n {\n  t = str(i) + str(k)\n  if 10 / (7 - i - k) > 10 { return t }\n } }\n return \"\"\n}\nvar s = \"\"\nfor i in 0..9 { s = s + deep(i) }\n// line 4: division by zero",
        // Numbers that a function outside of the loop makes smaller or larger.
        "var x = 0\nvar s = 0\nfor i in 0..40 {\n s = s + x\n x = i * 3 - 1\n}",
        "var x = 0\nvar s = 0\nfor i in 0..40 {\n s = s - x\n x = x - i\n if s > 500 { x = 20 - i }\n}",
        // Functions with code of their own that are called in one that is written out.
        "fn down(n) {\n if n == 0 { return 0 }\n return down(n - 1) + 1\n}\nfn short(n) { return down(n) + 1 }\nfn more(n) { return short(n) * 2 }\nvar t = []\nfor i in 120..135 { t = push(t, attempt(more(i))) }",
        // The way to the second call may go past the first one or not.
        "fn last(x) { return x + 1 }\nfn down(n, k) {\n var s = 0\n if n % 2 == k { s = last(n) }\n s = s + last(n)\n if n == 0 { return s }\n return down(n - 1, k) + s % 10\n}\nvar t = []\nfor i in 120..135 {\n t = push(t, attempt(down(i, 0)))\n t = push(t, attempt(down(i, 1)))\n}",
        // The function gives its argument back, as it is or with something new.
        "fn some(xs, x) {\n if x % 3 == 0 { return push(xs, x) }\n return xs\n}\nvar xs = []\nvar old = xs\nfor i in 0..40 {\n xs = some(xs, i)\n if i % 9 == 4 { old = xs }\n}",
        "fn some(xs, x) {\n var ys = xs\n if x % 3 == 0 { ys = push(ys, x) }\n if x % 5 == 0 { return xs }\n return ys\n}\nvar xs = []\nvar all = []\nfor i in 0..40 {\n xs = some(some(xs, i), i + 1)\n all = push(all, some(xs, i))\n if len(xs) > 9 { xs = [] }\n}",
        // A parameter that says more, or less, about the array than the variable.
        "fn get(a: Array, i) { return a[i] }\nfn first(a: Array<Int>) { return a[0] + len(a) }\nxs = [1, 2, 3]\nv = json_decode(\"[4, 5, 6]\")\nvar s = 0\nfor i in 0..40 { s = (s * 3 + get(xs, i % 3) * get(v, i % 3) + first(xs) - first(v)) % 1000 }",
        "fn get(a: Array, i) { return a[i] }\nvar xs = []\nvar s = []\nfor i in 0..20 {\n if len(xs) > 0 { s = push(s, get(xs, i % len(xs))) }\n xs = push(xs, i * 0.5)\n}",
        // The same in functions, where the first value is known and nobody else has the array.
        "fn f(n) {\n var x = 0\n var s = 0\n for i in 0..n {\n  s = s + x\n  x = i * 3 - 1\n }\n return s\n}\nvar t = []\nfor i in 0..20 { t = push(t, f(i)) }",
        "fn f(n) {\n var x = 5\n var s = 0\n for i in 0..n {\n  s = s * 2 % 1000 + x * 3\n  x = 50 - x\n  if x > 40 { x = x - i }\n }\n return s\n}\nvar t = []\nfor i in 0..20 { t = push(t, f(i)) }",
        "fn some(xs, x) {\n if x % 3 == 0 { return push(xs, x) }\n return xs\n}\nfn all(n) {\n var xs = []\n var old = xs\n for i in 0..n {\n  xs = some(xs, i)\n  if i % 9 == 4 { old = xs }\n }\n return [xs, old]\n}\nvar t = []\nfor i in 0..20 { t = push(t, all(i)) }",
        // More calls than are worth it.
        "fn f(x, y) {\n if x > y { return x * 2 - y }\n if x == y { return x + y * 3 }\n return y - x\n}\nvar s = 0\nfor i in 0..20 {\n a = f(i, 1) + f(i, 2) + f(i, 3) + f(i, 4) + f(i, 5) + f(i, 6) + f(i, 7)\n b = f(1, i) + f(2, i) + f(3, i) + f(4, i) + f(5, i) + f(6, i) + f(7, i)\n c = f(a, b) + f(b, a) + f(a, a) + f(b, b) + f(f(a, 1), f(b, 1)) + f(f(1, a), b)\n s = f(s, c) % 1000 + f(c, s) % 1000 + f(s, s) % 10\n}",
    ];
    cases.map(String::from).into()
}
#[test]
fn calls_by_hand() {
    for src in calls() {
        let error = src.split_once("// ").map_or("", |(_, e)| e);
        let (all, made) = agree(&src);
        assert_eq!(all[0], error, "{src}");
        assert!(made[0] > 0, "{src}")
    }
}
/// Loops that read and change arrays while others get them too, with elements of all kinds.
#[test]
fn arrays_by_hand() {
    const KINDS: [[&str; 3]; 5] = [
        ["1", "2", "3"],
        ["0.5", "1.5", "-2.5"],
        ["true", "false", "true"],
        ["\"a\"", "\"b\"", "\"c\" + \"d\""],
        ["[1]", "[2, 3]", "[]"],
    ];
    let cases = [
        // Someone gets the array in each round, in some of them, or while it is changed.
        (
            "START var s = []\nfor i in 0..40 {\n s = push(s, xs)\n xs = set_at(xs, i % 3, xs[(i + 1) % 3])\n}",
            "",
        ),
        (
            "START var old = xs\nfor i in 0..40 {\n if i % 7 == 3 { old = xs }\n xs = set_at(xs, i % 3, B)\n xs = set_at(xs, (i + 1) % 3, xs[i % 2])\n}",
            "",
        ),
        (
            "START var s = []\nfor i in 0..40 {\n xs = push(xs, xs[i])\n if i % 5 == 0 { s = push(s, {\"a\": xs}) }\n if i % 6 == 0 { s = push(s, str(xs)) }\n xs = push(xs, A)\n}",
            "",
        ),
        // Functions that keep it, and others that only look.
        (
            "START fn keep(a) { return [a, a] }\nfn deep(a) { return keep(a) }\nvar s = []\nfor i in 0..40 {\n k = deep(xs)\n xs = set_at(xs, i % 3, k[1][(i + 2) % 3])\n if i % 9 == 0 { s = push(s, k[0]) }\n}",
            "",
        ),
        (
            "START fn last(a, n) { return a[n - 1] }\nfn far(a) { return last(a, len(a)) }\nfor i in 0..40 {\n xs = push(xs, far(xs))\n xs = set_at(xs, i % len(xs), C)\n if len(xs) > 9 { xs = slice(xs, 4, 9) }\n}",
            "",
        ),
        (
            "START fn same(a) { return a }\nvar s = []\nfor i in 0..40 {\n ys = same(xs)\n xs = set_at(xs, i % 3, B)\n xs = push(xs, A)\n s = push(s, ys[i % 3])\n}",
            "",
        ),
        (
            "START fn swap(a, i, j) {\n t = a[i]\n b = set_at(a, i, a[j])\n return set_at(b, j, t)\n}\nvar s = []\nfor i in 0..40 {\n xs = swap(xs, i % 3, 1)\n xs = set_at(xs, 2, xs[0])\n if i % 8 == 0 { s = push(s, xs) }\n}",
            "",
        ),
        // A function of its own with loops, called while somebody else has the array or not.
        (
            "START fn work(a, n) {\n var b = a\n for i in 0..n {\n  b = set_at(b, i % 3, b[(i + 1) % 3])\n  if i % 4 == 1 { b = push(b, a[i % 3]) }\n }\n return b\n}\nys = work(xs, 9)\nfor i in 0..5 {\n xs = work(xs, i)\n xs = work(slice(xs, 0, 3), 5)\n}",
            "",
        ),
        // The loop goes through the array that changes.
        (
            "START for k in 0..4 { for x in xs {\n xs = set_at(xs, k % 3, x)\n if len(xs) < 20 { xs = push(xs, B) }\n} }",
            "",
        ),
        // Two of them change places.
        (
            "START var ys = [C, B, A]\nfor i in 0..40 {\n t = xs\n xs = ys\n ys = t\n xs = set_at(xs, i % 3, ys[0])\n for k in 0..2 { ys = set_at(ys, k, xs[k + 1]) }\n}",
            "",
        ),
        // Rows in a loop inside of another one.
        (
            "START var g = [xs, [B, B, B], xs]\nfor i in 0..12 {\n var row = g[i % 3]\n for k in 0..3 {\n  row = set_at(row, k, g[(i + 1) % 3][k])\n  if k == i { g = set_at(g, 0, row) }\n }\n row = push(row, row[1])\n g = set_at(g, i % 3, row)\n}",
            "",
        ),
        // A new array each time, or the end of the old one.
        (
            "START var s = []\nfor i in 0..40 {\n if i % 10 == 0 {\n  s = push(s, xs)\n  xs = [B, C]\n }\n xs = push(xs, A)\n if i % 7 == 0 { xs = slice(xs, 1, len(xs)) }\n xs = set_at(xs, 1, xs[len(xs) - 1])\n}",
            "",
        ),
        // It begins with nothing.
        (
            "var xs = []\nfor i in 0..40 {\n if i % 9 == 8 { xs = [] }\n xs = push(xs, B)\n xs = set_at(xs, len(xs) / 2, C)\n}",
            "",
        ),
        // Errors after some changes. All that was done stays.
        (
            "START for i in 0..40 {\n xs = set_at(xs, i % 3, xs[i / 10])\n xs = set_at(xs, i % 2, C)\n}",
            "line 3: index out of bounds",
        ),
        (
            "START var j = 2\nwhile true {\n xs = push(xs, A)\n xs = set_at(xs, j, B)\n j = j - 1\n}",
            "line 5: index out of bounds",
        ),
        (
            "START fn bad(a, i) {\n b = set_at(a, 0, a[1])\n return b[i]\n}\nvar n = 0\nfor i in 0..40 {\n r = attempt(bad(xs, i % 5))\n if r.ok { xs = set_at(xs, i % 3, r.value) } else { n = n + 1 }\n}",
            "",
        ),
        (
            "START while len(xs) < 40 {\n xs = push(xs, B)\n if len(xs) % 6 == 0 { continue }\n k = xs\n if len(xs) == 39 { break }\n xs = set_at(xs, 0, k[1])\n}",
            "",
        ),
        // Any values around these, which store them in another way.
        (
            "var xs = slice([A, B, C, 7, \"x\"], 0, 3)\nfor i in 0..40 {\n xs = set_at(xs, i % 3, xs[(i + 1) % 3])\n if i % 9 == 0 { xs = push(xs, A) }\n}",
            "",
        ),
    ];
    for (src, error) in cases {
        for kind in KINDS {
            let mut src = src.replace("START ", "var xs = [A, B, C]\n");
            for (name, x) in ["A", "B", "C"].iter().zip(kind) {
                src = src.replace(name, x)
            }
            let (all, made) = agree(&src);
            assert_eq!(all[0], error, "{src}");
            assert!(made[0] > 0, "{src}")
        }
    }
}
/// Work on a large value takes no memory for copies of it.
#[test]
fn changes_need_no_copies() {
    let start = "struct S { items: Array<Int>, n: Int }\nfn many(n) {\n var xs = []\n for i in 0..n { xs = push(xs, i) }\n return xs\n}\n";
    let programs = [
        "fn swap(xs, i, j) {\n old = xs[i]\n return set_at(set_at(xs, i, xs[j]), j, old)\n}\nvar xs = many(20000)\nfor i in 0..5000 { xs = swap(xs, i, i * 3) }",
        "fn add(xs, i) {\n var v = xs\n v = push(v, i)\n if i % 2 == 0 { return v }\n return set_at(v, i, 0)\n}\nvar xs = many(20000)\nfor i in 0..5000 { xs = add(xs, i) }",
        "fn half(xs, n) {\n if n == 0 { return xs }\n return half(set_at(xs, n, 0), n / 2)\n}\nvar xs = many(20000)\nfor i in 0..5000 { xs = half(xs, i) }",
        "var g = [many(20000), many(20000)]\nfor i in 0..5000 { g = set_at(g, i % 2, set_at(g[i % 2], i, 0)) }",
        "var g = [many(20000), many(20000)]\nfor i in 0..5000 {\n var row = g[i % 2]\n row = set_at(row, i, 0)\n g = set_at(g, i % 2, row)\n}",
        "var d = {\"a\": many(20000)}\nfor i in 0..5000 { d = put(d, \"a\", push(d.a, d[\"a\"][i])) }",
        "var s = S(many(20000), 0)\nfor i in 0..5000 { s = S(set_at(s.items, i, s.n), s.n + 1) }",
        "fn add(s, x) { return S(push(s.items, x), s.n + 1) }\nvar s = S(many(20000), 0)\nfor i in 0..5000 { s = add(s, i) }",
        "var q = many(20000)\nfor i in 0..5000 { q = slice(q, 0, len(q) - 1) }",
        "var d = {\"a\": \"0123456789\"}\nfor i in 0..5 { d = put(d, \"a\", d.a + d.a + d.a + d.a + d.a + d.a) }\nfor i in 0..5000 { d = put(d, \"a\", d.a + \"b\") }",
    ];
    let check = |src: &str, how: How, most: usize| {
        pool::tests::with_pool(|| {
            let before = memory::taken();
            let (all, _) = run(src, how);
            assert_eq!(all[0], "", "{src}");
            let new = memory::taken() - before;
            assert!(new < most, "{new} bytes for\n{src}")
        })
    };
    for src in programs {
        // One copy in each round would be some hundred MB.
        check(&format!("{start}{src}"), How::Ends(0), 30 << 20)
    }
    // Copies also count for the time after which code is worth making, so that few rounds
    // with very large values do not make them all.
    let few = [
        "fn swap(xs, i, j) {\n old = xs[i]\n return set_at(set_at(xs, i, xs[j]), j, old)\n}\nvar xs = many(200000)\nfor i in 0..400 { xs = swap(xs, i, i * 3) }",
        "fn cut(xs) { return slice(xs, 0, len(xs) - 1) }\nvar xs = many(200000)\nvar i = 0\nwhile i < 400 {\n xs = cut(xs)\n i = i + 1\n}",
        "fn turn(xs, n) {\n if n == 0 { return xs }\n return turn(push(xs, n), n - 1)\n}\nvar xs = many(200000)\nxs = turn(xs, 100)\nxs = turn(xs, 100)\nxs = turn(xs, 100)\nxs = turn(xs, 100)",
        "fn add(d, k) { return put(d, k, len(d)) }\nvar d = {}\nfor i in 0..20000 { d = put(d, str(i), i) }\nfor i in 0..400 { d = add(d, str(i * 7)) }",
        "fn line(s, i) { return s + str(i) }\nvar s = \"0123456789\"\nfor i in 0..17 { s = s + s }\nfor i in 0..400 { s = line(s, i) }",
    ];
    for src in few {
        check(&format!("{start}{src}"), How::Ends(HOT), 150 << 20)
    }
}

/// The type of a value in a random program.
/// Values whose types only the running program knows, as files and databases give them.
#[test]
fn any_values_by_hand() {
    let to_the_end = |src: &str| {
        let (all, made) = agree(src);
        assert!(all[0].is_empty() && made[0] > 0, "{} {made:?}", all[0])
    };
    // Every operator with every kind of value on each side, in this order.
    to_the_end(
        r#"struct P { a: Int, s: String }
struct Q { a: Int, s: String }
fn get(x, k) { return x[k] }
fn name(x) { return x.name }
fn plus(x, y) { return x + y }
fn minus(x, y) { return x - y }
fn times(x, y) { return x * y }
fn over(x, y) { return x / y }
fn rest(x, y) { return x % y }
fn less(x, y) { return [x < y, x <= y, x > y, x >= y] }
fn same(x, y) { return [x == y, x != y] }
fn there(x, y) { return has(x, y) }
fn more(x, y) { return push(x, y) }
fn into(x, i, y) { return set_at(x, i, y) }
fn named(x, k, y) { return put(x, k, y) }
fn size(x) { return len(x) }
fn turn(x, y) {
 var v = x
 v = y
 return v
}
fn fold(x, y) {
 var v = x
 for i in 0..2 { v = v + y }
 return v
}
fn known(x) { return [x == "text", x != "", "7" == x, x == "next", x != "8"] }
var out = []
all = [1, 0.5, true, "text", "next", "7", na(), [1, 2, 3], [0.5, 1.5], ["a", 1], [], {"name": "n", "7": 2}, P(1, "x"), Q(1, "x"), 0, 9223372036854775807, 2.0]
for x in all {
 for y in all {
  s = str(attempt(get(x, y))) + str(attempt(plus(x, y))) + str(attempt(minus(x, y)))
  t = str(attempt(times(x, y))) + str(attempt(over(x, y))) + str(attempt(rest(x, y)))
  u = str(attempt(less(x, y))) + str(attempt(same(x, y))) + str(attempt(there(x, y)))
  v = str(attempt(more(x, y))) + str(attempt(into(x, y, y))) + str(attempt(into(x, 1, y)))
  w = str(attempt(named(x, y, y))) + str(attempt(named(x, "name", y)))
  z = str(attempt(turn(x, y))) + str(attempt(fold(x, y)))
  out = push(out, s + t + u + v + w + z)
 }
 out = push(out, str(attempt(name(x))) + str(attempt(size(x))) + str(known(x)))
}"#,
    );
    // The program knows the type of one side.
    to_the_end(
        r#"fn ints(xs: Array<Int>, k, y) {
 s = str(attempt(xs[k])) + str(attempt(set_at(xs, k, y))) + str(attempt(push(xs, y)))
 return s + str(attempt(set_at(xs, k, 7))) + str(attempt(set_at(xs, 0, y)))
}
fn texts(xs: Array<String>, k, y) {
 return str(attempt(xs[k])) + str(attempt(set_at(xs, k, y))) + str(attempt(push(xs, y)))
}
fn counts(d: Dict<Int>, k, y) {
 s = str(attempt(d[k])) + str(attempt(put(d, k, y))) + str(attempt(has(d, k)))
 return s + str(attempt(put(d, "a", y))) + str(attempt(put(d, k, 3)))
}
fn text(s: String, k) {
 t = str(attempt(s[k])) + str(attempt(s + k)) + str(attempt(s == k)) + str(attempt(s < k))
 return t + str(attempt(k + s)) + str(attempt(k != s)) + str(attempt(contains(s, k)))
}
fn number(n: Int, x: Float64, b: Bool, k) {
 s = str(attempt(n + k)) + str(attempt(k - n)) + str(attempt(x * k)) + str(attempt(k / x))
 t = str(attempt(k % n)) + str(attempt(n < k)) + str(attempt(k >= x)) + str(attempt(b == k))
 return s + t + str(attempt(n == k)) + str(attempt(b && k)) + str(attempt(k || b)) + str(attempt(!k))
}
fn wrong(x: Float64) { return x.s }
var out = []
for k in [0, 1, 3, 0 - 1, 0.5, 0.0, true, "a", "b", "", na(), [1], {"a": 1}] {
 for y in [5, 0.5, "t", na(), true, [2]] {
  out = push(out, ints([1, 2, 3], k, y) + ints([], k, y))
  out = push(out, texts(["x", "y"], k, y) + counts({"a": 1, "c": 2}, k, y))
 }
 out = push(out, text("héllo", k) + number(3, 0.5, true, k) + number(0, 0.0, false, k))
 out = push(out, str(attempt(wrong(0.5))))
}"#,
    );
    // Dicts with few and many names, which are short and long, and stand at other places.
    to_the_end(
        r#"fn build(n, start) {
 var d = {"x": 0.5}
 for i in 0..n { d = put(d, start + str(i), i) }
 return d
}
fn total(r) {
 var t = r.x
 if has(r, "k3") { t = t + r.k3 }
 if has(r, "k15") { t = t + r["k15"] }
 if has(r, "k16") { t = t + r.k16 }
 if has(r, "a_name_with_more_than_thirty_two_letters") { t = t + r.a_name_with_more_than_thirty_two_letters }
 if has(r, "a_name_with_more_than_thirty_two_letterz") { t = t + 2 * r.a_name_with_more_than_thirty_two_letterz }
 if has(r, "name_with_16_let") { t = t + 3 * r.name_with_16_let }
 if has(r, "name_with_17_lett") { t = t + 5 * r.name_with_17_lett }
 if has(r, "ชื่อ") { t = t + 7 * r["ชื่อ"] }
 if has(r, "") { t = t + 11 * r[""] }
 return t
}
var all = []
for n in [0, 3, 4, 14, 15, 16, 17, 40] {
 all = push(all, build(n, "k"))
 all = push(all, put(build(n, "k"), "a_name_with_more_than_thirty_two_letters", n))
 all = push(all, put(build(n, "j"), "a_name_with_more_than_thirty_two_letterz", n * 0.5))
 all = push(all, put(put(build(n, "name_with_16_le"), "name_with_16_let", 1), "name_with_17_lett", 2))
 all = push(all, put(put({"x": 1.5}, "ชื่อ", n), "", 1))
}
var t = 0.0
for i in 0..3 { for r in all { t = t + total(r) } }
for r in all { all = push(all, put(put(r, "x", r.x + 1), "k15", 0.5)) }
for r in all { t = t + total(r) }
last = attempt(all[0].nothing)"#,
    );
    // Parts of parts change, while somebody else may have them too.
    to_the_end(
        r#"fn step(state, i) {
 var s = state
 s = put(s, "n", s.n + 1)
 s = put(s, "log", push(s.log, i))
 s = put(s, "deep", put(s.deep, "k", put(s.deep.k, "v", s.deep.k.v * 2 % 1000 + i)))
 return put(s, "rows", set_at(s.rows, i % 3, put(s.rows[i % 3], "c", s.rows[i % 3].c + 0.5)))
}
var s = json_decode("{\"n\": 0, \"log\": [], \"deep\": {\"k\": {\"v\": 1}}, \"rows\": [{\"c\": 1}, {\"c\": 2.5}, {\"c\": 0}]}")
var kept = []
for i in 0..40 {
 s = step(s, i)
 if i % 9 == 0 { kept = push(kept, s) }
 if len(s.log) > 20 { s = put(s, "log", slice(s.log, 0, 5)) }
}
var a = json_decode("[[1, 2], [3, \"x\"], [0.5], [], {\"a\": [1]}]")
b = a
for i in 0..5 {
 a = set_at(a, 0, push(a[0], i))
 a = set_at(a, 1, set_at(a[1], 1, a[1]))
 a = set_at(a, 3, push(a[3], str(i)))
 a = set_at(a, 4, put(a[4], "a", push(a[4].a, a[2][0])))
}
var all = json_decode("{\"xs\": [5, 3, 9, 1, 7, 2, 8]}")
for r in 0..6 {
 for i in 0..len(all.xs) - 1 {
  if all.xs[i] > all.xs[i + 1] {
   t = all.xs[i]
   all = put(all, "xs", set_at(all.xs, i, all.xs[i + 1]))
   all = put(all, "xs", set_at(all.xs, i + 1, t))
  }
 }
}"#,
    );
    // Arrays store their values in many ways. New values may need another one.
    to_the_end(
        r#"fn look(x) {
 var s = ""
 for i in 0..len(x) { s = s + str(x[i]) + ";" }
 for v in x { s = s + str(v == na()) }
 return s
}
all = {"i": [1, 2, 3], "mi": [1, na(), 3], "x": [0.5, 1.5], "mx": [na(), 2.5], "b": [true, false], "t": ["a", "b"], "m": [1, "a", 0.5, true, na()], "e": [], "c": split("a-b-a-b", "-"), "n": [[1], [2, 3]]}
var out = []
for k in ["i", "mi", "x", "mx", "b", "t", "m", "e", "c", "n"] {
 out = push(out, look(all[k]))
 for v in [1, 0.5, "z", true, na(), [1]] {
  var w = all[k]
  w = push(w, v)
  w = push(w, v)
  w = set_at(w, len(w) - 1, 3)
  w = push(w, "end")
  out = push(out, look(w) + str(attempt(set_at(all[k], 9, v))))
 }
}"#,
    );
    // The same for arrays that store their values in many ways, which may have no such part.
    let table = r#"struct S { more: Array<Int>, n: Int }
table = read_csv("DATA")
fn more(a, i) {
 var b = a
 b = put(b, "list", push(b.list[i].more, 1))
 return b
}
fn named(a, i) {
 var b = a
 b = put(b, "list", push(b.list[i]["more"], 1))
 return b
}
fn deep(a, i) {
 var b = a
 b = put(b, "list", push(b.list[i].more.more, 1))
 return b
}
fn second(a, i) {
 var b = a
 b = put(b, "list", push(b.list[i][1], 1))
 return b
}
fn longer(a, i) {
 var b = a
 b = put(b, "list", set_at(b.list, i, b.list[i] + "!"))
 return b
}
var out = []
for list in [table["ชื่อ"], table.ราคา, [1, 2], [0.5, 1.5], [true, false], [1, na()], ["a", "b"], [{"more": [1]}, {"more": {"more": [2]}}], [S([1], 2), S([3], 4)], [[1, [2]], [[3], 4]], "ab", 5, {"more": [1], "0": {"more": [2]}}, []] {
 for i in [0, 1, 2, "0", "more", 0.5] {
  var t = str(attempt(more({"list": list}, i))) + str(attempt(named({"list": list}, i)))
  t = t + str(attempt(deep({"list": list}, i))) + str(attempt(second({"list": list}, i)))
  out = push(out, t + str(attempt(longer({"list": list}, i))))
 }
}
var kept = []
var d = {"list": table["ชื่อ"], "n": 0}
for i in 0..9 {
 d = put(d, "list", set_at(d.list, i % 3, d.list[i % 3] + "!"))
 d = put(d, "list", push(d.list, d.list[i]))
 if i % 4 == 0 { kept = push(kept, d) }
}"#;
    to_the_end(&table.replace("DATA", &file("data.csv")));
    // Conditions, and variables that stay as they are after an error.
    let (all, _) = agree(
        r#"rows = json_decode("[{\"kind\": \"a\", \"on\": true, \"n\": 1}, {\"kind\": \"a kind with a long name, more than 32 bytes\", \"on\": false, \"n\": 4.5}, {\"n\": 7, \"kind\": \"\", \"on\": false}]")
var t = 0.0
var n = 0
var s = ""
for i in 0..40 {
 r = rows[i % 3]
 if r.kind == "a" { n = n + 1 }
 if r.kind != "b" { n = n + 10 }
 if r.kind == rows[(i + 1) % 3].kind || r.kind == "c" { n = n + 10000 }
 if r.kind == "a kind with a long name, more than 32 bytes" { n = n + 100 }
 if r.on || r.n > 5 { n = n + 1000 }
 if !r.on && r.n >= 4.5 { t = t + r.n * 0.5 }
 s = r.kind + slice(s + "123456789", 0, 5)
 if i == 35 { t = t + r.kind }
}"#,
    );
    assert!(all[0].contains("line 14: "), "{}", all[0]);
}

#[derive(Clone, PartialEq, Debug)]
enum T {
    Int,
    Real,
    Bool,
    Text,
    Point,
    /// A struct that has only numbers.
    Spot,
    /// A struct with values that have owners of their own.
    Bag,
    List(Box<T>),
    Dict(Box<T>),
    /// A Dict with values of many types, as files and databases give them. Only the running
    /// program knows what its parts are.
    Record,
    /// An array of the same kind.
    Mixed,
    Any,
}
/// The parts of a record.
fn parts() -> [(&'static str, T); 7] {
    [
        ("n", T::Int),
        ("x", T::Real),
        ("s", T::Text),
        ("ok", T::Bool),
        ("xs", T::List(Box::new(T::Int))),
        ("d", T::Dict(Box::new(T::Int))),
        ("p", T::Point),
    ]
}
struct Call {
    name: String,
    args: Vec<T>,
    gives: T,
    /// About how many statements run.
    cost: usize,
}
/// Writes programs. It knows the type of each name, so that most of them run for a while.
struct Writer {
    seed: u64,
    src: String,
    /// Names with their types, and whether they can change. The innermost block is last.
    vars: Vec<(String, T, bool)>,
    /// Where the innermost block starts.
    block: usize,
    calls: Vec<Call>,
    names: usize,
    loops: usize,
    rounds: usize,
    cost: usize,
    /// What `return` gives.
    gives: Option<T>,
    /// Numbers that were asked for before, with the variables in them. Asking for the same
    /// again often gives something else, because one of these has changed.
    asked: Vec<Asked>,
}
struct Asked {
    t: T,
    text: String,
    vars: Vec<(String, T)>,
}
impl Writer {
    fn new(seed: u64) -> Self {
        Self {
            seed: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
            src: String::new(),
            vars: vec![],
            block: 0,
            calls: vec![],
            names: 0,
            loops: 0,
            rounds: 1,
            cost: 0,
            gives: None,
            asked: vec![],
        }
    }
    fn next(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 11) as usize % n
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.next(n) == 0
    }
    fn pick(&mut self, of: &[&str]) -> String {
        of[self.next(of.len())].into()
    }
    fn name(&mut self) -> String {
        self.names += 1;
        format!("v{}", self.names)
    }
    fn plain_type(&mut self) -> T {
        [
            T::Int,
            T::Int,
            T::Real,
            T::Bool,
            T::Text,
            T::Text,
            T::Point,
            T::Spot,
            T::Spot,
        ][self.next(9)]
        .clone()
    }
    fn some_type(&mut self) -> T {
        match self.next(18) {
            0..5 => self.plain_type(),
            5..8 => T::List(Box::new(self.plain_type())),
            8 | 9 => T::Dict(Box::new(self.plain_type())),
            10..13 => self.nested_type(),
            13 | 14 => T::Record,
            15 => T::List(Box::new(T::Record)),
            16 => T::Mixed,
            _ => T::Any,
        }
    }
    /// The type of a value with arrays in it.
    fn nested_type(&mut self) -> T {
        let list = Box::new(T::List(Box::new(self.plain_type())));
        match self.next(3) {
            0 => T::List(list),
            1 => T::Dict(list),
            _ => T::Bag,
        }
    }
    /// The type as a program writes it, when it can.
    fn written(t: &T) -> &'static str {
        match t {
            T::Int => "Int",
            T::Real => "Float64",
            T::Bool => "Bool",
            T::Text => "String",
            T::Point => "P",
            T::Spot => "Q",
            T::Bag => "B",
            T::List(t) => match **t {
                T::Int => "Array<Int>",
                T::Real => "Array<Float64>",
                T::Bool => "Array<Bool>",
                T::Text => "Array<String>",
                T::Point => "Array<P>",
                T::Spot => "Array<Q>",
                _ => "Array",
            },
            T::Dict(t) => match **t {
                T::Int => "Dict<Int>",
                T::Text => "Dict<String>",
                _ => "Dict",
            },
            T::Record => "Dict",
            T::Mixed => "Array",
            T::Any => "",
        }
    }
    /// A variable of the type that nothing else hides.
    fn var(&mut self, t: &T, mutable: bool) -> Option<String> {
        let all = self.vars.iter().enumerate();
        let fits: Vec<_> = all
            .filter(|(i, (n, ty, m))| {
                ty == t && (*m || !mutable) && !self.vars[i + 1..].iter().any(|v| v.0 == *n)
            })
            .map(|(_, v)| v.0.clone())
            .collect();
        (!fits.is_empty()).then(|| fits[self.next(fits.len())].clone())
    }
    fn expr(&mut self, t: &T, deep: usize) -> String {
        if deep == 0 || !matches!(t, T::Int | T::Real) {
            return self.new_expr(t, deep);
        }
        if self.one_in(4)
            && let Some(x) = self.again(t)
        {
            return x;
        }
        let x = self.new_expr(t, deep);
        // Calls may take long.
        let calls = (0..self.calls.len()).any(|i| x.contains(&format!("f{i}(")));
        if !calls && x.len() < 60 {
            let known = |(n, _, _): &&(String, T, bool)| {
                x.match_indices(n.as_str())
                    .any(|(i, _)| !x[i + n.len()..].starts_with(|c: char| c.is_ascii_digit()))
            };
            let vars = self.vars.iter().filter(known);
            self.asked.push(Asked {
                t: t.clone(),
                text: x.clone(),
                vars: vars.map(|v| (v.0.clone(), v.1.clone())).collect(),
            })
        }
        x
    }
    /// A number that was asked for before, if all variables in it are still there.
    fn again(&mut self, t: &T) -> Option<String> {
        let there = |(n, t): &(String, T)| {
            let last = self.vars.iter().rev().find(|v| v.0 == *n);
            last.is_some_and(|v| v.1 == *t)
        };
        let last = self.asked.iter().rev().take(20);
        let all = last.filter(|x| x.t == *t && x.vars.iter().all(there));
        let all: Vec<_> = all.map(|x| x.text.clone()).collect();
        (!all.is_empty()).then(|| all[self.next(all.len())].clone())
    }
    fn new_expr(&mut self, t: &T, deep: usize) -> String {
        if self.one_in(150) {
            // Something of another type, which is mostly an error.
            let t = self.some_type();
            return self.leaf(&t);
        }
        if deep == 0 || self.one_in(3) {
            return self.leaf(t);
        }
        if self.one_in(6)
            && let Some(call) = self.call(t, deep - 1)
        {
            return call;
        }
        if self.one_in(8) {
            let list = T::List(Box::new(t.clone()));
            if let Some(xs) = self.var(&list, false) {
                return format!("{xs}[{}]", self.place(&xs, deep - 1));
            }
        }
        if self.one_in(10) {
            let dict = T::Dict(Box::new(t.clone()));
            if let Some(d) = self.var(&dict, false) {
                return match self.next(3) {
                    0 => format!("{d}.a"),
                    1 => format!("{d}[\"b\"]"),
                    _ => format!("{d}[{}]", self.key()),
                };
            }
        }
        if self.one_in(6)
            && let Some(field) = Self::field(t)
            && let Some(b) = self.var(&T::Bag, false)
        {
            return format!("{b}.{field}");
        }
        if self.one_in(5)
            && let Some(part) = self.part(t)
        {
            return part;
        }
        let d = deep - 1;
        if matches!(t, T::Bool | T::Text | T::Any) && self.one_in(8) {
            let (e, _) = self.risky(d);
            return match t {
                T::Bool => format!("attempt({e}).ok"),
                T::Text => format!("attempt({e})[\"error\"]"),
                _ if self.one_in(2) => format!("attempt({e}).value"),
                _ => format!("attempt({e})"),
            };
        }
        match t {
            T::Int | T::Real | T::Bool if self.one_in(5) => {
                let field = match t {
                    T::Int => "n",
                    T::Real => "z",
                    _ => "ok",
                };
                format!("{}.{field}", self.expr(&T::Spot, d))
            }
            T::Int | T::Real | T::Text if self.one_in(12) => {
                let f = self.pick(&["max", "min"]);
                if self.one_in(2) {
                    return format!("{f}({}, {})", self.expr(t, d), self.expr(t, d));
                }
                let list = self.expr(&T::List(Box::new(t.clone())), d);
                match self.one_in(2) {
                    true => format!("{f}(push({list}, {}))", self.expr(t, d)),
                    false => format!("sort(push({list}, {}))[0]", self.expr(t, d)),
                }
            }
            T::Int => match self.next(9) {
                0..5 => {
                    let op = self.pick(&["+", "-", "*", "/", "%", "+", "-"]);
                    let (a, b) = (self.expr(t, d), self.expr(t, d));
                    match op.as_str() {
                        // Mostly no error.
                        "/" | "%" if !self.one_in(20) => format!("({a} {op} ({b} % 5 + 7))"),
                        "*" => format!("({a} % 1000 * {b} % 1000)"),
                        _ => format!("({a} {op} {b})"),
                    }
                }
                5 => format!("len({})", self.expr(&T::Text, d)),
                6 => {
                    let t = self.plain_type();
                    format!("len({})", self.expr(&T::List(Box::new(t)), d))
                }
                7 => format!("{}.a", self.expr(&T::Point, d)),
                _ => {
                    let f = self.pick(&["int", "round"]);
                    format!("{f}({} % 100.0)", self.expr(&T::Real, d))
                }
            },
            T::Real => match self.next(8) {
                0..4 => {
                    let op = self.pick(&["+", "-", "*", "/", "%"]);
                    let left = if self.one_in(3) { T::Int } else { T::Real };
                    let (a, b) = (self.expr(&left, d), self.expr(t, d));
                    match op.as_str() {
                        "/" if !self.one_in(20) => format!("({a} / (abs({b}) + 0.5))"),
                        _ => format!("({a} {op} {b})"),
                    }
                }
                4 => format!("f64({})", self.expr(&T::Int, d)),
                5 => format!("sqrt(abs({}))", self.expr(t, d)),
                6 => format!("{}.x", self.expr(&T::Point, d)),
                _ => self.pick(&["random()", "sum([1.5, 2.0])", "pow(1.5, 2)"]),
            },
            T::Bool => match self.next(9) {
                0..4 => {
                    let t = [T::Int, T::Real, T::Text][self.next(3)].clone();
                    let op = match t {
                        T::Text => self.pick(&["==", "!="]),
                        _ => self.pick(&["<", "<=", ">", ">=", "==", "!="]),
                    };
                    format!("{} {op} {}", self.expr(&t, d), self.expr(&t, d))
                }
                4 | 5 => {
                    let op = self.pick(&["&&", "||"]);
                    format!("({} {op} {})", self.expr(t, d), self.expr(t, d))
                }
                6 => format!("!({})", self.expr(t, d)),
                7 => {
                    let t = if self.one_in(2) { T::Any } else { self.some_type() };
                    format!("is_na({})", self.expr(&t, d))
                }
                _ => {
                    let f = self.pick(&["contains", "starts_with", "ends_with"]);
                    let (a, b) = (self.expr(&T::Text, d), self.expr(&T::Text, d));
                    format!("{f}({a}, {b})")
                }
            },
            T::Text => match self.next(8) {
                0..3 => format!("({} + {})", self.expr(t, d), self.expr(t, d)),
                3 | 4 => {
                    let t = self.some_type();
                    format!("str({})", self.expr(&t, d))
                }
                5 => {
                    let f = self.pick(&["upper", "lower", "trim"]);
                    format!("{f}({})", self.expr(t, d))
                }
                6 => format!("slice({} + \"abc\", 1, 3)", self.expr(t, d)),
                _ => match self.var(t, false) {
                    Some(s) => format!("({s} + \"é\")[{}]", self.next(2)),
                    None => self.leaf(t),
                },
            },
            T::Spot => match self.next(5) {
                0 => {
                    let (q, k) = (self.expr(t, d), self.expr(&T::Real, d));
                    format!("moved({q}, {k})")
                }
                1 => format!("nearer({}, {})", self.expr(t, d), self.expr(t, d)),
                _ => {
                    let (z, n) = (self.expr(&T::Real, d), self.expr(&T::Int, d));
                    format!("Q({z}, {n}, {})", self.expr(&T::Bool, d))
                }
            },
            T::Point => format!(
                "P({}, {}, {})",
                self.expr(&T::Int, d),
                self.expr(&T::Real, d),
                self.expr(&T::Text, d)
            ),
            T::Bag => {
                let [ints, counts] = [T::List, T::Dict].map(|f| f(Box::new(T::Int)));
                format!(
                    "B({}, {}, {}, {})",
                    self.expr(&ints, d),
                    self.expr(&counts, d),
                    self.expr(&T::Text, d),
                    self.expr(&T::Int, d)
                )
            }
            T::List(of) => match self.next(7) {
                0..3 => {
                    let n = self.next(4);
                    let items: Vec<_> = (0..n).map(|_| self.expr(of, d)).collect();
                    format!("[{}]", items.join(", "))
                }
                3 => format!("push({}, {})", self.expr(t, d), self.expr(of, d)),
                4 => format!("slice({}, 0, 1)", self.leaf_list(t, of)),
                // Has room for a missing value.
                5 => format!(
                    "set_at([{}, na()], 1, {})",
                    self.expr(of, d),
                    self.expr(of, d)
                ),
                _ if **of == T::Text => {
                    format!("split({} + \"-b-c\", \"-\")", self.expr(of, d))
                }
                _ => format!("set_at({}, 0, {})", self.leaf_list(t, of), self.expr(of, d)),
            },
            T::Dict(of) => match self.next(3) {
                0 => format!(
                    "put({}, {}, {})",
                    self.leaf(t),
                    self.key(),
                    self.expr(of, d)
                ),
                _ => format!(
                    "{{\"a\": {}, \"b\": {}}}",
                    self.expr(of, d),
                    self.expr(of, d)
                ),
            },
            T::Record => match self.next(4) {
                0 => {
                    let (name, x) = self.new_part(d);
                    format!("put({}, \"{name}\", {x})", self.leaf(t))
                }
                1 => "json_decode(\"{\\\"n\\\": 3, \\\"x\\\": 0.5, \\\"s\\\": \\\"a\\\", \\\"ok\\\": true, \\\"xs\\\": [1, 2], \\\"d\\\": {\\\"a\\\": 1}, \\\"p\\\": {\\\"a\\\": 1, \\\"x\\\": 2.5, \\\"s\\\": \\\"\\\"}}\")".into(),
                _ => self.record(d),
            },
            T::Mixed => {
                let all: Vec<_> = parts().iter().map(|(_, t)| self.expr(t, d)).collect();
                format!("[{}]", all.join(", "))
            }
            T::Any => match self.next(6) {
                0 => {
                    let (a, b) = (self.expr(t, d), self.expr(t, d));
                    let test = self.pick(&["==", "!="]);
                    format!("({a} {test} {b})")
                }
                1 => format!("[1, \"a\", 0.5, true][{}]", self.next(4)),
                3 => "na()".into(),
                2 => format!(
                    "{}[{}]",
                    self.pick(&["[1, na(), 3]", "[na(), 2.5, na()]"]),
                    self.next(3)
                ),
                _ => {
                    let t = self.some_type();
                    self.expr(&t, d)
                }
            },
        }
    }
    fn record(&mut self, deep: usize) -> String {
        let mut all: Vec<_> = parts()
            .iter()
            .map(|(name, t)| format!("\"{name}\": {}", self.expr(t, deep)))
            .collect();
        // Names may be in any order.
        let first = self.next(all.len());
        all.swap(0, first);
        format!("{{{}}}", all.join(", "))
    }
    /// A name of a record with a new value, which now and then has another type.
    fn new_part(&mut self, deep: usize) -> (&'static str, String) {
        let (name, t) = parts()[self.next(7)].clone();
        let t = if self.one_in(60) {
            self.plain_type()
        } else {
            t
        };
        (name, self.expr(&t, deep))
    }
    /// A part with this type, from a value that says nothing about it.
    fn part(&mut self, t: &T) -> Option<String> {
        let i = parts().iter().position(|(_, x)| x == t)?;
        let name = parts()[i].0;
        let many = T::List(Box::new(T::Record));
        let from = match self.next(4) {
            0 => {
                let all = self.var(&T::Mixed, false)?;
                return Some(match self.next(3) {
                    0 => format!("{all}[abs_int({i})]"),
                    _ => format!("{all}[{i}]"),
                });
            }
            1 => {
                let all = self.var(&many, false)?;
                format!("{all}[{}]", self.place(&all, 0))
            }
            _ => self.var(&T::Record, false)?,
        };
        Some(match self.next(3) {
            0 => format!("{from}[\"{name}\"]"),
            _ => format!("{from}.{name}"),
        })
    }
    /// The field of a bag that has this type.
    fn field(t: &T) -> Option<&'static str> {
        Some(match t {
            T::List(of) if **of == T::Int => "xs",
            T::Dict(of) if **of == T::Int => "d",
            T::Text => "s",
            T::Int => "n",
            _ => return None,
        })
    }
    /// Something that often fails, and its type.
    fn risky(&mut self, deep: usize) -> (String, T) {
        let t = self.plain_type();
        let e = match self.next(6) {
            0 | 1 => {
                let (a, b) = (self.expr(&T::Int, deep), self.expr(&T::Int, deep));
                return (format!("({a} / ({b} % 3))"), T::Int);
            }
            2 => {
                let digits = self.pick(&["\"12\"", "\"x\"", "str(7)"]);
                return (format!("parse_int({digits})"), T::Int);
            }
            3 => {
                let xs = self.expr(&T::List(Box::new(t.clone())), deep);
                format!("{xs}[{}]", self.next(3))
            }
            4 => self.call(&t, deep).unwrap_or_else(|| self.leaf(&t)),
            _ => self.expr(&t, deep),
        };
        (e, t)
    }
    /// An array that is not empty.
    fn leaf_list(&mut self, t: &T, of: &T) -> String {
        match self.var(t, false) {
            Some(xs) => format!("push({xs}, {})", self.leaf(of)),
            None => format!("[{}, {}]", self.leaf(of), self.leaf(of)),
        }
    }
    /// An index that is mostly inside.
    fn place(&mut self, xs: &str, deep: usize) -> String {
        if self.one_in(40) {
            return self.expr(&T::Int, deep);
        }
        match self.next(3) {
            0 => format!("len({xs}) - 1"),
            1 => "0".into(),
            _ => format!("abs_int({}) % len({xs})", self.expr(&T::Int, deep)),
        }
    }
    fn key(&mut self) -> String {
        match self.next(30) {
            0..12 => "\"a\"".into(),
            12..20 => "\"b\"".into(),
            20..28 => format!("str({} % 2 + 5)", self.leaf(&T::Int)),
            _ => self.leaf(&T::Text),
        }
    }
    fn leaf(&mut self, t: &T) -> String {
        if !self.one_in(4)
            && let Some(n) = self.var(t, false)
        {
            return n;
        }
        match t {
            T::Int => self.next(12).to_string(),
            T::Real => self.pick(&["0.5", "1.0", "2.25", "0.1", "100.0"]),
            T::Bool => self.pick(&["true", "false"]),
            T::Text => self.pick(&["\"\"", "\"a\"", "\"b c\"", "\"ก\"", "\"xyz\""]),
            T::Spot => {
                let (n, ok) = (self.leaf(&T::Int), self.leaf(&T::Bool));
                format!("Q(1.5, {n}, {ok})")
            }
            T::Point => {
                let (a, s) = (self.leaf(&T::Int), self.leaf(&T::Text));
                format!("P({a}, 0.5, {s})")
            }
            T::Bag => {
                let (n, s) = (self.leaf(&T::Int), self.leaf(&T::Text));
                format!("B([{n}, 4], {{\"a\": {n}}}, {s}, 1)")
            }
            T::List(of) => {
                let n = self.next(3);
                let items: Vec<_> = (0..n).map(|_| self.leaf(of)).collect();
                format!("[{}]", items.join(", "))
            }
            T::Dict(of) => {
                if self.one_in(4) {
                    return "{}".into();
                }
                format!("{{\"a\": {}, \"b\": {}}}", self.leaf(of), self.leaf(of))
            }
            T::Record => self.record(0),
            T::Mixed => {
                let all: Vec<_> = parts().iter().map(|(_, t)| self.leaf(t)).collect();
                format!("[{}]", all.join(", "))
            }
            T::Any => {
                let t = self.plain_type();
                self.leaf(&t)
            }
        }
    }
    fn call(&mut self, t: &T, deep: usize) -> Option<String> {
        let left = 1500usize.saturating_sub(self.cost) / self.rounds;
        let fits: Vec<_> = (0..self.calls.len())
            .filter(|&i| self.calls[i].gives == *t && self.calls[i].cost < left)
            .collect();
        if fits.is_empty() {
            return None;
        }
        let i = fits[self.next(fits.len())];
        self.cost += self.calls[i].cost * self.rounds;
        let args = self.calls[i].args.clone();
        let args: Vec<_> = args.iter().map(|t| self.expr(t, deep)).collect();
        Some(format!("{}({})", self.calls[i].name, args.join(", ")))
    }
    fn line(&mut self, s: &str) {
        let short = s.contains("= set_at(") || s.contains("= put(");
        if short && self.one_in(3) {
            self.src.push_str(&with_brackets(s))
        } else {
            self.src.push_str(s)
        }
        self.src.push('\n')
    }
    /// Text and arrays must not grow without end.
    fn shorten(&mut self, n: &str, t: &T) {
        match t {
            T::Text => self.line(&format!("if len({n}) > 60 {{ {n} = \"z\" }}")),
            T::List(_) => self.line(&format!("if len({n}) > 9 {{ {n} = slice({n}, 0, 3) }}")),
            T::Bag => {
                let long = format!("len({n}.s) > 60 || len({n}.xs) > 9");
                self.line(&format!(
                    "if {long} {{ {n} = B([7], {n}.d, \"z\", {n}.n) }}"
                ))
            }
            T::Record => {
                let long = format!("len({n}.s) > 60 || len({n}.xs) > 9");
                self.line(&format!(
                    "if {long} {{ {n} = put(put({n}, \"s\", \"z\"), \"xs\", [7]) }}"
                ))
            }
            T::Mixed => {
                let long = format!("len({n}[2]) > 60 || len({n}[4]) > 9");
                self.line(&format!(
                    "if {long} {{ {n} = set_at(set_at({n}, 2, \"z\"), 4, [7]) }}"
                ));
                self.line(&format!("if len({n}) > 9 {{ {n} = slice({n}, 0, 7) }}"))
            }
            _ => {}
        }
    }
    fn statement(&mut self, deep: usize) {
        self.cost += self.rounds;
        match self.next(24) {
            22 if self.loops < 3 && self.rounds < 40 => self.work(),
            23 if self.loops < 2 && self.rounds < 20 => self.grid(),
            16.. => self.change(),
            0..3 => self.declare(2),
            3..7 => {
                let t = self.some_type();
                let Some(n) = self.var(&t, true) else {
                    return self.declare(2);
                };
                let e = self.expr(&t, 2);
                match t {
                    T::Int if self.one_in(3) => {
                        let e = self.expr(&t, 1);
                        self.line(&format!("{n} += {e}"));
                        self.line(&format!("{n} = {n} % 100000"))
                    }
                    _ => self.line(&format!("{n} = {e}")),
                }
                self.shorten(&n, &t)
            }
            7..10 => {
                // In place.
                let of = self.plain_type();
                let t = match self.next(3) {
                    0 => T::Text,
                    1 => T::Dict(Box::new(of.clone())),
                    _ => T::List(Box::new(of.clone())),
                };
                let Some(n) = self.var(&t, true) else {
                    return self.declare(1);
                };
                match t {
                    T::Text => {
                        let (a, b) = (self.expr(&t, 1), self.expr(&t, 1));
                        self.line(&format!("{n} = {n} + {a} + {b}"))
                    }
                    T::Dict(_) => {
                        let (k, x) = (self.key(), self.expr(&of, 1));
                        self.line(&format!("{n} = put({n}, {k}, {x})"))
                    }
                    _ if self.one_in(3) => {
                        let (i, x) = (self.place(&n, 1), self.expr(&of, 1));
                        self.line(&format!(
                            "if len({n}) > 0 {{ {n} = set_at({n}, {i}, {x}) }}"
                        ))
                    }
                    _ => {
                        let x = self.expr(&of, 1);
                        self.line(&format!("{n} = push({n}, {x})"))
                    }
                }
                self.shorten(&n, &t)
            }
            10 | 11 if deep > 0 => {
                let c = self.expr(&T::Bool, 2);
                self.line(&format!("if {c} {{"));
                self.block(deep - 1, |_| {});
                if self.one_in(2) {
                    self.line("} else {");
                    self.block(deep - 1, |_| {})
                }
                self.line("}")
            }
            12..15 if deep > 0 && self.loops < 3 && self.rounds < 60 => self.a_loop(deep - 1),
            14 => {
                let (e, t) = self.risky(1);
                let r = self.name();
                self.line(&format!("{r} = attempt({e})"));
                let ok = self.pick(&[".ok", "[\"ok\"]"]);
                let value = self.pick(&[".value", "[\"value\"]"]);
                match self.var(&t, true) {
                    Some(n) => {
                        self.line(&format!("if {r}{ok} {{ {n} = {r}{value} }}"));
                        self.shorten(&n, &t)
                    }
                    None => self.line(&format!("str({r}{value})")),
                }
            }
            15 if self.loops > 0 && self.one_in(2) => {
                let c = self.expr(&T::Bool, 1);
                let end = self.pick(&["break", "continue"]);
                self.line(&format!("if {c} {{ {end} }}"))
            }
            15 if self.gives.is_some() => {
                let t = self.gives.clone().unwrap_or(T::Int);
                let (c, x) = (self.expr(&T::Bool, 1), self.expr(&t, 1));
                self.line(&format!("if {c} {{ return {x} }}"))
            }
            _ => {
                let t = self.some_type();
                let e = self.expr(&t, 2);
                self.line(&format!("str({e})"))
            }
        }
    }
    /// A loop that works on one array, while others get it too.
    fn work(&mut self) {
        let of = match self.next(5) {
            0 => T::List(Box::new(self.plain_type())),
            _ => self.plain_type(),
        };
        let list = T::List(Box::new(of.clone()));
        let Some(n) = self.var(&list, true) else {
            return self.declare_as(list, 1);
        };
        let (i, old, all) = (self.name(), self.name(), self.name());
        let (x, count) = (self.leaf(&of), 4 + self.next(9));
        self.cost += 4 * count * self.rounds;
        // It never gets shorter than that.
        self.line(&format!("while len({n}) < 3 {{ {n} = push({n}, {x}) }}"));
        self.line(&format!("var {old} = {n}\nvar {all} = []"));
        self.line(&format!("for {i} in 0..{count} {{"));
        let places = [0; 3].map(|_| match self.next(60) {
            0 => i.clone(),
            x => format!("({i} * {} + {}) % len(#)", 1 + x % 3, x % 4),
        });
        for _ in 0..2 + self.next(5) {
            let [from, to] = [0; 2].map(|_| places[self.next(3)].clone());
            let x = match self.next(8) {
                0 | 1 => self.leaf(&of),
                2 => format!("{old}[{i} % 3]"),
                3 => format!("look(#, {i})"),
                4 => format!("hold(#, {i})"),
                _ => format!("#[{from}]"),
            };
            let (now, end) = (self.next(4), self.pick(&["break", "continue"]));
            let line = match self.next(18) {
                0..5 => format!("# = set_at(#, {to}, {x})"),
                16 => format!("if #[{from}] == {x} {{ {all} = push({all}, [#[{from}], {x}]) }}"),
                17 => format!("if {i} % 4 == {now} {{ # = set_at(#, {from}, #[{to}]) }}"),
                5..7 => format!("# = push(#, {x})"),
                7 => format!("{old} = #"),
                8 => format!("if {i} % 4 == {now} {{ {old} = # }}"),
                9 => format!("{all} = push({all}, #)"),
                10 => "for j in 0..len(#) { # = set_at(#, j, #[len(#) - 1 - j]) }".into(),
                11 => format!("for x in # {{ # = set_at(#, {to}, x) }}"),
                12 => "if len(#) > 4 { # = slice(#, 1, len(#)) }".into(),
                13 => format!("# = turn(#, {i})"),
                14 => format!("{old} = turn({old}, {i})"),
                _ => format!("if {i} % 4 == {now} {{ {end} }}"),
            };
            self.line(&line.replace('#', &n))
        }
        self.line(&format!("if len({n}) > 9 {{ {n} = slice({n}, 2, 6) }}\n}}"));
        self.vars.push((all, T::List(Box::new(list.clone())), true));
        self.vars.push((old, list, true))
    }
    /// Loops over the elements of arrays in an array, while others get these arrays too.
    fn grid(&mut self) {
        let of = match self.next(6) {
            0 => T::List(Box::new(T::Int)),
            _ => self.plain_type(),
        };
        let [n, old, all, rows, y, x, k] = [0; 7].map(|_| self.name());
        let (h, w) = (2 + self.next(3), 2 + self.next(4));
        self.cost += 4 * h * w * self.rounds;
        let items = [self.leaf(&of), self.leaf(&of)];
        let items: Vec<_> = (0..w).map(|i| items[i % 2].as_str()).collect();
        let items = items.join(", ");
        match self.next(3) {
            // All of them are one array.
            0 => self.line(&format!("{k} = [{items}]\nvar {n} = [{k}, {k}, {k}, {k}]")),
            _ => self.line(&format!(
                "var {n} = []\nfor i in 0..4 {{ {n} = push({n}, [{items}]) }}"
            )),
        }
        self.line(&format!("var {old} = {n}\nvar {all} = []\nvar {rows} = []"));
        let (far, first) = (usize::from(self.one_in(12)), self.next(2));
        let mut places = vec![
            y.clone(),
            y.clone(),
            format!("({y} + 1) % len(#)"),
            format!("{y} * 3 % 4"),
            "0".into(),
            format!("{all}at[{x} % 3]"),
        ];
        let mut inner = vec![
            x.clone(),
            x.clone(),
            format!("({x} + {y}) % {w}"),
            "0".into(),
            format!("{w} - 1 - {x} % {w}"),
        ];
        if first == 1 {
            places.extend([format!("{y} - 1"), format!("{y} - 1")]);
            inner.extend([format!("{x} - 1"), format!("{x} - 1")])
        }
        if self.one_in(9) {
            inner.push(format!("{x} / ({y} - 1)"))
        }
        self.line(&format!("{all}at = [0, 2, 1]"));
        self.line(&format!("for {y} in {first}..{} {{", h + far));
        if self.one_in(2) {
            let line = self.pick(&["up = #[Y * 2 % 4]", "OLD = #", "ROWS = push(ROWS, #[Y])"]);
            let line = line.replace("OLD", &old).replace("ROWS", &rows);
            self.line(&line.replace('#', &n).replace('Y', &y))
        }
        let turns = self.one_in(3);
        if turns {
            self.line(&format!("var {k} = {first}\nwhile {k} < {} {{", w + far));
            self.line(&format!("{x} = {k}\n{k} += 1"))
        } else {
            self.line(&format!("for {x} in {first}..{} {{", w + far))
        }
        let few = [0; 3].map(|_| {
            let (i, j) = (self.next(places.len()), self.next(inner.len()));
            (places[i].clone(), inner[j].clone())
        });
        for _ in 0..2 + self.next(4) {
            let [(i, j), (i2, j2)] = [0; 2].map(|_| few[self.next(3)].clone());
            let v = match self.next(8) {
                0 | 1 => self.leaf(&of),
                2 => format!("{old}[{i2}][{j2}]"),
                3 => format!("cell(#, {i2}, {j2})"),
                4 if of == T::Int => format!("(#[{i2}][{j2}] % 100 * 3 + {x})"),
                4 if of == T::Real => format!("(#[{i2}][{j2}] * 0.5 + #[{i}][{j}])"),
                _ => format!("#[{i2}][{j2}]"),
            };
            let (now, end) = (self.next(w), self.pick(&["break", "continue"]));
            let set = format!("# = set_at(#, {i}, set_at(#[{i}], {j}, {v}))");
            let line = match self.next(24) {
                0..9 => set,
                9 => format!("{all} = push({all}, #[{i}][{j}])"),
                10 => format!("if #[{i}][{j}] == {v} {{ {set} }}"),
                11 => format!("if {x} % 4 == {now} {{ {old} = # }}"),
                12 => format!("if {x} == {now} {{ {rows} = push({rows}, #[{i}]) }}"),
                13 => format!("if {x} == {now} {{ # = set_at(#, {i}, #[{i2}]) }}"),
                14 => format!("if {x} == {now} {{ # = set_at(#, {i}, push(#[{i2}], {v})) }}"),
                15 => format!("if {x} == {now} && len(#) < 7 {{ # = push(#, #[{i}]) }}"),
                16 => format!("{old} = set_at({old}, {i}, set_at({old}[{i}], {j}, #[{i2}][{j2}]))"),
                17 => format!("if {x} + {y} == {now} {{ {end} }}"),
                18 => format!(
                    "{rows}r = attempt(#[{i} + {}][{j}])\nif {rows}r.ok {{ {all} = push({all}, {rows}r.value) }}",
                    self.next(4)
                ),
                19 => format!("if {x} == {now} {{ # = flip(#, {i}) }}"),
                20 => format!("if {x} == {now} {{ {rows} = push({rows}, look(#, {i})) }}"),
                21 => format!(
                    "for j in 0..{w} {{ # = set_at(#, {i}, set_at(#[{i}], j, #[{i2}][j])) }}"
                ),
                22 => format!("var r = #[{i}]\nr = set_at(r, {j}, {v})\n# = set_at(#, {i}, r)"),
                _ => format!("for r in # {{ # = set_at(#, {i}, set_at(#[{i}], {j}, r[{j2}])) }}"),
            };
            self.line(&line.replace('#', &n))
        }
        self.line("}\n}");
        self.line(&format!(
            "if len({all}) > 9 {{ {all} = slice({all}, 0, 9) }}"
        ));
        self.vars.push((all, T::List(Box::new(of.clone())), true));
        let row = T::List(Box::new(of));
        for n in [n, old, rows] {
            self.vars.push((n, T::List(Box::new(row.clone())), true))
        }
    }
    /// Changes a part of a value, or has a function change it.
    fn change(&mut self) {
        if self.one_in(3) {
            return self.change_part();
        }
        let of = self.plain_type();
        let list = T::List(Box::new(of.clone()));
        let what = self.next(9);
        let t = match what {
            0..3 => T::List(Box::new(list.clone())),
            3 => T::Dict(Box::new(list.clone())),
            4 | 5 => T::Bag,
            6 | 7 => list.clone(),
            _ => {
                let gives: Vec<_> = self.calls.iter().map(|c| c.gives.clone()).collect();
                match gives.len() {
                    0 => T::Bag,
                    n => gives[self.next(n)].clone(),
                }
            }
        };
        let Some(n) = self.var(&t, true) else {
            return self.declare_as(t, 1);
        };
        let x = self.leaf(&of);
        // Now and then somebody else has it too, or looks at it.
        let look = |w: &mut Self, n: &str| {
            if w.one_in(4) {
                let line = w.pick(&["str(#)", "same = #", "if # == # { str(1) }"]);
                w.line(&line.replace('#', n))
            }
        };
        match what {
            // A row changes where it is.
            0 => {
                let i = self.place(&n, 1);
                let other = if self.one_in(5) {
                    self.place(&n, 1)
                } else {
                    i.clone()
                };
                let row = match self.next(4) {
                    0 => format!("slice({n}[{other}], 0, len({n}[{other}]) / 2)"),
                    1 => format!("set_at(push({n}[{other}], {x}), 0, {x})"),
                    _ => format!("push({n}[{other}], {x})"),
                };
                self.line(&format!(
                    "if len({n}) > 0 {{ {n} = set_at({n}, {i}, {row}) }}"
                ))
            }
            // It goes out and comes back.
            1 | 2 => {
                let (i, row) = (self.place(&n, 1), self.name());
                self.line(&format!("if len({n}) > 0 {{\nvar {row} = {n}[{i}]"));
                look(self, &n);
                self.line(&format!("{row} = push({row}, {x})"));
                if self.one_in(2) {
                    self.line(&format!("{row} = set_at({row}, 0, {row}[len({row}) - 1])"))
                }
                look(self, &row);
                self.shorten(&row, &list);
                self.line(&format!("{n} = set_at({n}, {i}, {row})"));
                look(self, &row);
                self.line("}")
            }
            3 => {
                let k = self.key();
                self.line(&format!(
                    "if has({n}, {k}) {{ {n} = put({n}, {k}, push({n}[{k}], {x})) }} else {{ {n} = put({n}, {k}, [{x}]) }}"
                ))
            }
            4 | 5 => {
                let xs = match self.next(4) {
                    0 => format!("{n}.xs"),
                    1 => format!("set_at(push({n}.xs, {n}.n), 0, 3)"),
                    2 => format!("slice({n}.xs, len({n}.xs) / 2, len({n}.xs))"),
                    _ => format!("push({n}.xs, len({n}.s))"),
                };
                let d = match self.next(3) {
                    0 => format!("put({n}.d, {}, {n}.n)", self.key()),
                    _ => format!("{n}.d"),
                };
                let s = self.pick(&["#.s", "#.s + str(#.n)", "\"-\" + #.s"]);
                let s = s.replace('#', &n);
                let last = self.pick(&["#.n", "#.n + 1", "len(#.xs)"]).replace('#', &n);
                self.line(&format!("{n} = B({xs}, {d}, {s}, {last})"))
            }
            6 => {
                let (i, j, old) = (self.place(&n, 1), self.place(&n, 1), self.name());
                self.line(&format!("if len({n}) > 1 {{\n{old} = {n}[{i}]"));
                self.line(&format!("{n} = set_at({n}, {i}, {n}[{j}])"));
                look(self, &n);
                self.line(&format!("{n} = set_at({n}, {j}, {old})\n}}"))
            }
            7 => {
                let cut = self.pick(&[
                    "slice(#, 1, len(#))",
                    "slice(#, 0, len(#) - 1)",
                    "slice(#, len(#) / 3, len(#) / 2)",
                    "slice(#, 0, len(#))",
                ]);
                let cut = cut.replace('#', &n);
                self.line(&format!("if len({n}) > 0 {{ {n} = {cut} }}"))
            }
            // The function gets the variable that takes its answer.
            _ => {
                let left = 1500usize.saturating_sub(self.cost) / self.rounds;
                let good = |c: &&Call| c.gives == t && c.args.contains(&t) && c.cost < left;
                let Some(call) = self.calls.iter().find(good) else {
                    return;
                };
                let (name, args) = (call.name.clone(), call.args.clone());
                self.cost += call.cost * self.rounds;
                let mut there = false;
                let args: Vec<_> = args
                    .iter()
                    .map(|a| {
                        if *a == t && (!there || self.one_in(3)) {
                            there = true;
                            return n.clone();
                        }
                        self.expr(a, 1)
                    })
                    .collect();
                self.line(&format!("{n} = {name}({})", args.join(", ")))
            }
        }
        self.shorten(&n, &t)
    }
    /// The same for a value of many types.
    fn change_part(&mut self) {
        let many = T::List(Box::new(T::Record));
        let t = [T::Record, T::Record, T::Mixed, many.clone()][self.next(4)].clone();
        let Some(n) = self.var(&t, true) else {
            return self.declare_as(t, 1);
        };
        let i = self.next(7);
        let (name, of) = parts()[i].clone();
        // Where the part is, and what changes it to `#`.
        let (part, change) = match t {
            T::Mixed => (format!("{n}[{i}]"), format!("set_at({n}, {i}, #)")),
            T::Record => (format!("{n}.{name}"), format!("put({n}, \"{name}\", #)")),
            _ => {
                let i = self.place(&n, 1);
                (
                    format!("{n}[{i}].{name}"),
                    format!("set_at({n}, {i}, put({n}[{i}], \"{name}\", #))"),
                )
            }
        };
        self.line(&format!("if len({n}) > 0 {{"));
        let mut from = part.clone();
        let out = self.one_in(3);
        if out {
            from = self.name();
            self.line(&format!("var {from} = {part}"));
            if self.one_in(4) {
                self.line(&format!("str({n})"))
            }
        }
        let x = match of {
            T::Int => match self.next(3) {
                0 => format!("({from} * 3 + {}) % 1000", self.leaf(&of)),
                1 => format!("{from} % 1000 - 1"),
                _ => format!("{} - {from} % 1000", self.leaf(&of)),
            },
            T::Real => match self.next(3) {
                0 => format!("{from} * 0.5 + {}", self.leaf(&T::Int)),
                1 => format!("{} / (abs({from}) + 1)", self.leaf(&T::Int)),
                _ => format!("{} - {from}", self.leaf(&of)),
            },
            T::Text => match self.next(3) {
                0 => format!("{} + {from}", self.leaf(&of)),
                1 => format!("str({from} == {})", self.leaf(&of)),
                _ => format!("{from} + {}", self.leaf(&of)),
            },
            T::Bool => {
                let t = [T::Int, T::Real, T::Text, T::Bool][self.next(4)].clone();
                let test = match t {
                    T::Int | T::Real => self.pick(&["<", "<=", ">", ">=", "==", "!="]),
                    _ => self.pick(&["==", "!="]),
                };
                let (a, b) = (self.expr(&t, 1), self.expr(&t, 1));
                format!("{from} == ({a} {test} {b})")
            }
            T::List(_) => {
                let x = self.expr(&T::Int, 1);
                match self.next(4) {
                    0 => format!("set_at(push({from}, {x}), 0, {x})"),
                    1 => format!("slice({from}, len({from}) / 2, len({from}))"),
                    _ => format!("push({from}, {x})"),
                }
            }
            T::Dict(_) => format!("put({from}, {}, {})", self.key(), self.expr(&T::Int, 1)),
            _ => format!("P({from}.a % 100 + 1, {from}.x, {from}.s)"),
        };
        if out {
            self.line(&format!("{from} = {x}"));
            if self.one_in(4) {
                self.line(&format!("str({n} == {n})"))
            }
        }
        let x = if out { from } else { x };
        self.line(&format!("{n} = {}\n}}", change.replace('#', &x)));
        self.shorten(&n, &t)
    }
    fn declare(&mut self, deep: usize) {
        let t = self.some_type();
        self.declare_as(t, deep)
    }
    fn declare_as(&mut self, t: T, deep: usize) {
        let mut n = self.name();
        // Sometimes a name that hides another one.
        if self.one_in(8) && self.block > 0 {
            let i = self.next(self.block);
            let old = self.vars[i].0.clone();
            if !self.vars[self.block..].iter().any(|v| v.0 == old) {
                n = old
            }
        }
        let e = self.expr(&t, deep);
        let ty = Self::written(&t);
        let mutable = !self.one_in(4);
        // Without a type an old name would change.
        let var = if mutable || !n.starts_with('v') {
            "var "
        } else {
            ""
        };
        let hides = self.vars.iter().any(|v| v.0 == n);
        if !ty.is_empty() && (self.one_in(3) || hides && !mutable) {
            self.line(&format!("{var}{n}: {ty} = {e}"))
        } else if hides && !mutable {
            return;
        } else {
            self.line(&format!("{var}{n} = {e}"))
        }
        self.vars.push((n, t, mutable))
    }
    fn block(&mut self, deep: usize, first: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.block, self.vars.len());
        first(self);
        for _ in 0..1 + self.next(4) {
            self.statement(deep)
        }
        self.vars.truncate(self.block);
        self.block = outer
    }
    fn a_loop(&mut self, deep: usize) {
        let count = 2 + self.next(6);
        let (rounds, n) = (self.rounds, self.name());
        self.loops += 1;
        match self.next(if deep > 0 { 9 } else { 4 }) {
            8 => {
                let path = file(if self.one_in(9) {
                    "broken.csv"
                } else {
                    "rows.csv"
                });
                self.line(&format!("for {n} in csv_rows(\"{path}\") {{"));
                self.rounds *= 5;
                let row = T::List(Box::new(T::Text));
                self.block(deep, |w| w.vars.push((n, row, false)))
            }
            0 | 1 => {
                let from = self.next(3);
                self.line(&format!("for {n} in {from}..{} {{", from + count));
                self.rounds *= count;
                self.block(deep, |w| w.vars.push((n, T::Int, false)))
            }
            2 => {
                let t = match self.next(5) {
                    0 => T::Record,
                    _ => self.plain_type(),
                };
                let list = T::List(Box::new(t.clone()));
                let xs = self.expr(&list, 1);
                self.line(&format!("for {n} in {xs} {{"));
                self.rounds *= 5;
                self.block(deep, |w| w.vars.push((n, t, false)))
            }
            _ => {
                // The number of rounds is a variable that nothing else changes.
                self.line(&format!("var {n} = 0"));
                self.vars.push((n.clone(), T::Int, false));
                let c = if self.one_in(2) {
                    format!(" && {}", self.expr(&T::Bool, 1))
                } else {
                    String::new()
                };
                self.line(&format!("while {n} < {count}{c} {{"));
                self.rounds *= count;
                self.block(deep, |w| w.line(&format!("{n} = {n} + 1")))
            }
        }
        self.line("}");
        self.loops -= 1;
        self.rounds = rounds
    }
    fn function(&mut self) {
        let name = format!("f{}", self.calls.len());
        let mut args: Vec<_> = (0..self.next(4)).map(|_| self.some_type()).collect();
        if self.one_in(3) {
            args.insert(0, self.nested_type())
        }
        if self.one_in(4)
            && let Some(t) = args.first()
        {
            args.push(t.clone())
        }
        let gives = match args.first() {
            Some(t) if self.one_in(2) => t.clone(),
            _ => self.some_type(),
        };
        let mut head = vec![];
        let outer = std::mem::take(&mut self.vars);
        for t in &args {
            let n = self.name();
            let ty = Self::written(t);
            head.push(if ty.is_empty() || self.one_in(2) {
                n.clone()
            } else {
                format!("{n}: {ty}")
            });
            self.vars.push((n, t.clone(), false))
        }
        // Sometimes it calls itself.
        let again = self.one_in(4);
        if again {
            head.insert(0, "left: Int".into())
        }
        let ty = Self::written(&gives);
        let ty = if ty.is_empty() || self.one_in(2) {
            String::new()
        } else {
            format!(" -> {ty}")
        };
        self.line(&format!("fn {name}({}){ty} {{", head.join(", ")));
        (self.cost, self.rounds, self.block) = (0, 1, 0);
        self.gives = Some(gives.clone());
        if again {
            let x = self.expr(&gives, 1);
            self.line(&format!("if left <= 0 {{ return {x} }}"))
        }
        // A parameter cannot change itself, so that functions begin like this.
        if args.first() == Some(&gives) && self.one_in(2) {
            let (n, old) = (self.name(), self.vars[0].0.clone());
            self.line(&format!("var {n} = {old}"));
            self.vars.push((n, gives.clone(), true))
        }
        for _ in 0..1 + self.next(4) {
            self.statement(2)
        }
        let x = match self.var(&gives, true) {
            Some(n) if self.one_in(2) => n,
            _ => self.expr(&gives, 2),
        };
        if again {
            let args: Vec<_> = args.iter().map(|t| self.expr(t, 1)).collect();
            let args = ["left - 1".to_string()].into_iter().chain(args);
            let args = args.collect::<Vec<_>>().join(", ");
            let c = self.expr(&T::Bool, 1);
            self.line(&format!("if {c} {{ return {name}({args}) }}"))
        }
        self.line(&format!("return {x}\n}}"));
        self.gives = None;
        self.vars = outer;
        let cost = self.cost + 1;
        self.calls.push(if again {
            let first = [T::Int].into_iter();
            Call {
                name,
                args: first.chain(args).collect(),
                gives,
                cost: cost * 12,
            }
        } else {
            Call {
                name,
                args,
                gives,
                cost,
            }
        });
        (self.cost, self.rounds, self.block) = (0, 1, 0)
    }
    fn program(mut self) -> String {
        self.line("struct P { a: Int, x: Float64, s: String }");
        self.line("struct B { xs: Array<Int>, d: Dict<Int>, s: String, n: Int }");
        // Its fields are in registers when nobody needs all of it.
        self.line("struct Q { z: Float64, n: Int, ok: Bool }");
        self.line("fn moved(q: Q, k) -> Q {\n if q.n % 7 == 6 { return q }\n return Q(q.z * 0.5 + k, q.n % 1000 + 1, !q.ok)\n}");
        self.line("fn nearer(a, b) {\n var c = a\n if b.z < a.z { c = b }\n return c\n}");
        self.line("fn abs_int(n: Int) -> Int { if n < 0 { return 0 - n }\n return n }");
        // They look at an array, keep it for a while or change it.
        self.line("fn look(a, i) { return a[i % len(a)] }");
        self.line("fn hold(a, i) {\n if i % 3 == 0 { return look(a, i) }\n b = [a, a]\n return b[1][i % len(a)]\n}");
        self.line("fn turn(a, i) { return set_at(a, 0, hold(a, i)) }");
        self.line("fn cell(a, i, j) { return a[i][j] }");
        self.line("fn flip(a, i) {\n var b = a\n for j in 0..len(b[i]) { b = set_at(b, i, set_at(b[i], j, a[i][len(a[i]) - 1 - j])) }\n return b\n}");
        for _ in 0..self.next(4) {
            self.function()
        }
        for _ in 0..3 + self.next(4) {
            self.declare(1)
        }
        for _ in 0..1 + self.next(3) {
            match self.next(5) {
                0 => self.work(),
                1 => self.grid(),
                _ => self.a_loop(2),
            }
            for _ in 0..self.next(3) {
                self.statement(1)
            }
        }
        self.src
    }
}
/// Many programs, on all CPUs.
/// Whether a function that calls itself gives on a value put together with itself. A text gets
/// so long that way that no memory is enough.
fn doubles(src: &str) -> bool {
    let calls = src.lines().filter(|l| l.contains("(left - 1"));
    calls.into_iter().any(|line| {
        let names = line.split(|c: char| !c.is_alphanumeric());
        let mut names = names.filter(|n| n.starts_with('v') && n[1..].parse::<u32>().is_ok());
        names.any(|n| line.matches(&format!("+ {n}")).count() > 0 && line.matches(n).count() > 1)
    })
}
fn random_programs(from: u64, count: u64, workers: usize) {
    let next = std::sync::atomic::AtomicU64::new(from);
    let done = std::sync::Mutex::new([0usize; 4]);
    let (next, done) = (&next, &done);
    std::thread::scope(|s| {
        for worker in 0..workers {
            s.spawn(move || {
                loop {
                    let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if seed >= from + count {
                        break;
                    }
                    let src = Writer::new(seed).program();
                    if doubles(&src) {
                        continue;
                    }
                    if std::env::var("TAI_SHOW").is_ok() {
                        println!("{src}")
                    }
                    // Only one at a time can have the pool.
                    let (all, made) = match worker {
                        0 => agree(&src),
                        _ => pool::tests::deep(|| check(&src)),
                    };
                    let mut done = done.lock().unwrap();
                    done[0] += usize::from(all[0].is_empty());
                    done[1] += usize::from(made[0] > 0);
                    done[2] += usize::from(made[1] > 0);
                    done[3] += 1
                }
            });
        }
    });
    let done = done.lock().unwrap();
    println!("ran to the end, loops, functions, all: {done:?}");
    // Otherwise the programs test little.
    assert!(done[0] * 3 > done[3] && done[1] * 2 > done[3], "{done:?}");
}
#[test]
fn random_programs_match_the_interpreter() {
    let number = |name| std::env::var(name).ok().and_then(|x| x.parse().ok());
    let workers = number("TAI_WORKERS").map(|n| n as usize);
    let cpus = || std::thread::available_parallelism().map_or(2, |n| n.get());
    random_programs(
        number("TAI_SEED").unwrap_or(0),
        number("TAI_COUNT").unwrap_or(1500),
        workers.unwrap_or_else(cpus),
    )
}
/// Writes programs with functions as values, names in calls, places in loops and bits. The
/// large writer above does not know the types of functions.
struct Small(Writer);
impl Small {
    fn number(&mut self, deep: usize, names: &[String]) -> String {
        if deep == 0 || self.0.one_in(4) {
            return match self.0.next(4) {
                0 => format!("{}", self.0.next(9)),
                1 => self.0.pick(&["0xff", "0b101", "-3", "7"]),
                _ => names[self.0.next(names.len())].clone(),
            };
        }
        let d = deep - 1;
        let (a, b) = (self.number(d, names), self.number(d, names));
        match self.0.next(16) {
            0 => format!("(({a} + {b}) % 9973)"),
            1 => format!("({a} - {b}) % 9973"),
            2 => format!("(({a} % 90) * ({b} % 90))"),
            3 => format!("bit_and({a}, {b})"),
            4 => format!("bit_or({a}, {b}) % 9973"),
            5 => format!("bit_xor({a}, {b}) % 9973"),
            // Now and then a wrong number of places.
            6 => format!("shift_right({a}, bit_and({b}, 63))"),
            7 if self.0.one_in(6) => format!("shift_left({a}, {b}) % 9973"),
            7 => format!("shift_left({a}, bit_and({b}, 7)) % 9973"),
            8 => format!("bit_not({a})"),
            9 => format!("area({a}, tall = {b})"),
            10 => format!("area(tall = {a}, wide = {b}, more = 1)"),
            11 => format!("area({a})"),
            12 => format!("twice({}, {a})", self.function(d, names)),
            13 => format!("fs[abs_int({a}) % len(fs)]({b})"),
            14 => format!("worth(figure({a}))"),
            _ => {
                let (f, list) = (self.function(d, names), self.list(d, names));
                let start = self.0.pick(&["reduce", "map", "filter"]);
                match start.as_str() {
                    "reduce" => {
                        let mut inside = names.to_vec();
                        inside.extend(["p".into(), "q".into()]);
                        let x = self.number(d, &inside);
                        format!("reduce({list}, {a}, fn(p, q) = ({x}) % 9973)")
                    }
                    "map" => format!("int(sum(map({list}, {f})))"),
                    _ => format!("len({list} |> filter(fn(x) = x % 3 != {b} % 3))"),
                }
            }
        }
    }
    fn function(&mut self, deep: usize, names: &[String]) -> String {
        if self.0.one_in(3) {
            return self.0.pick(&["add_one", "fs[0]", "adder(4)", "abs_int"]);
        }
        let mut inside = names.to_vec();
        let x = self.0.name();
        inside.push(x.clone());
        format!("fn({x}) = ({}) % 9973", self.number(deep, &inside))
    }
    fn list(&mut self, deep: usize, names: &[String]) -> String {
        match self.0.next(4) {
            0 => format!("map(xs, {})", self.function(deep.min(1), names)),
            1 => format!("sort_by(xs, fn(x) = -x % {})", 2 + self.0.next(5)),
            2 => format!("[{}, 5, 6]", self.number(deep.min(1), names)),
            _ => "xs".into(),
        }
    }
    fn program(mut self) -> String {
        let mut out = String::from(
            "fn upto(n) {\nvar out = []\nfor i in 0..n { out = push(out, i) }\nreturn out\n}\n\
             fn abs_int(x: Int) -> Int { if x < 0 { return -x }\nreturn x }\nfn add_one(x) = x + 1\nfn twice(f, x) = f(f(x))\nfn adder(n) = fn(x) = x + n\n\
             fn area(wide, tall = 3, more = 0) = wide % 90 * (tall % 90) + more\n\
             enum Shape { Empty, Round(r: Int), Rect(w: Int, h: Int), Many(all: Array<Int>, last: Shape) }\n\
             fn figure(x: Int) -> Shape {\nn = x % 4\nif n == 1 { return Round(x) }\nif n == 2 { return Rect(h = x, w = 3) }\n\
             if n == 3 { return Many([x, 2], figure(x / 4)) }\nreturn Empty\n}\n\
             fn worth(s) -> Int {\nmatch s {\nRound(r) { return r % 99 }\nMany(all, last) { return all[0] % 99 + worth(last) }\n\
             Rect(w, h) { return w * (h % 99) }\nEmpty { return 0 }\n}\n}\n\
             var s = Round(4)\nvar xs = [5, 3, 8, 1]\nvar fs = [add_one, fn(x) = x % 100 * 2]\nvar t = 1\nvar n = 2\n",
        );
        let names = ["t", "n"].map(String::from).to_vec();
        let mut inside = names.clone();
        inside.extend(["i".into(), "x".into()]);
        for _ in 0..2 + self.0.next(3) {
            let rounds = 5 + self.0.next(60);
            let head = match self.0.next(3) {
                0 => "for i, x in xs {".to_owned(),
                1 => format!("for i, x in map(upto({rounds}), fn(v) = v * 3) {{"),
                _ => format!("for i in 0..{rounds} {{\nx = i % 7"),
            };
            out += &head;
            out.push('\n');
            for _ in 0..1 + self.0.next(3) {
                let line = match self.0.next(7) {
                    0 => format!("n = ({}) % 9973", self.number(3, &inside)),
                    5 => format!("s = figure({})", self.number(2, &inside)),
                    6 => {
                        let mut more = inside.clone();
                        more.extend(["p".into(), "q".into()]);
                        format!(
                            "match {} {{\nRect(p, q) {{ t = (t + {}) % 9973 }}\nMany(all, _) {{ xs = all }}\n\
                             {} }}",
                            self.0.pick(&["s", "figure(i)", "figure(t)"]),
                            self.number(2, &more),
                            self.0.pick(&[
                                "else { n = n + 1 }",
                                "Round, Empty { continue }",
                                "Round { n = worth(s) }\nEmpty { break }"
                            ])
                        )
                    }
                    1 => format!(
                        "if len(fs) < 6 {{ fs = push(fs, {}) }}",
                        self.function(2, &inside)
                    ),
                    2 => format!(
                        "if len(xs) < 9 {{ xs = push(xs, {}) }}",
                        self.number(2, &inside)
                    ),
                    _ => format!("t = (t + {}) % 9973", self.number(3, &inside)),
                };
                out += &line;
                out.push('\n')
            }
            out += "}\n"
        }
        out
    }
}
#[test]
fn random_functions_match_the_interpreter() {
    let number = |name| std::env::var(name).ok().and_then(|x| x.parse::<u64>().ok());
    let from = number("TAI_SEED").unwrap_or(0);
    let count = number("TAI_COUNT").unwrap_or(150);
    let next = std::sync::atomic::AtomicU64::new(from);
    let done = std::sync::Mutex::new([0usize; 3]);
    std::thread::scope(|s| {
        for _ in 0..number("TAI_WORKERS").unwrap_or(4) {
            s.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if seed >= from + count {
                        break;
                    }
                    let src = Small(Writer::new(seed)).program();
                    let (all, made) = pool::tests::deep(|| check(&src));
                    let mut done = done.lock().unwrap();
                    done[0] += usize::from(all[0].is_empty());
                    done[1] += usize::from(made[0] > 0);
                    done[2] += usize::from(made[1] > 0);
                    if std::env::var("TAI_SHOW").is_ok() {
                        println!("{seed}: {}\n{src}", all[0])
                    }
                }
            });
        }
    });
    let done = done.into_inner().unwrap();
    println!("ran to the end, loops, functions: {done:?} of {count}");
    // Otherwise the programs test little.
    assert!(
        done[0] * 2 > count as usize && done[1] * 2 > count as usize,
        "{done:?}"
    );
}
pub mod memory {
    // Counts the blocks of each thread, and spoils what is given back, so that a value used
    // after its end does not go unnoticed.
    use crate::pool::{Pool, tests::*};
    use std::{
        alloc::{GlobalAlloc, Layout},
        cell::Cell,
    };
    thread_local! {
        static LIVE: Cell<isize> = const { Cell::new(0) };
        static TAKEN: Cell<usize> = const { Cell::new(0) };
    }
    /// All bytes that this thread ever asked for.
    pub fn taken() -> usize {
        TAKEN.get()
    }
    /// Blocks in use. Those of the pool are counted there, because machine code takes them
    /// itself.
    pub fn live() -> isize {
        LIVE.get() + used()
    }
    /// Runs something that gives its memory to another thread or takes from there, and says
    /// how many blocks it leaves here.
    pub fn exchanged<T>(run: impl FnOnce() -> T, left: impl Fn(&T) -> isize) -> T {
        let before = live();
        let done = run();
        LIVE.set(LIVE.get() + before + left(&done) - live());
        done
    }
    fn count(at: *mut u8, n: isize) {
        if !inside(at.addr()) {
            // A thread that ends has no counter any more.
            let _ = LIVE.try_with(|x| x.set(x.get() + n));
        }
    }
    pub struct Counting;
    // SAFETY: the pool does the work. What it gives and takes is only written to.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            // SAFETY: as above.
            unsafe {
                let new = Pool.alloc(layout);
                if !new.is_null() {
                    let _ = TAKEN.try_with(|x| x.set(x.get() + layout.size()));
                    count(new, 1);
                    new.write_bytes(0xc5, layout.size())
                }
                new
            }
        }
        unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
            count(at, -1);
            // SAFETY: as above.
            unsafe {
                at.write_bytes(0xd7, layout.size());
                Pool.dealloc(at, layout)
            }
        }
    }
}
