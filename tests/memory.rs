use std::{fs, process::Command};
fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tai"))
}
fn exercise(name: &str, src: &str, expected: &str) {
    let dir = std::env::temp_dir().join(format!("tai-{name}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("test.tai");
    let app = dir.join("app");
    fs::write(&input, src).unwrap();
    let run = cli().arg("run").arg(&input).output().unwrap();
    let built = cli()
        .arg("build")
        .arg(&input)
        .arg("--native")
        .arg("-o")
        .arg(&app)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let native = Command::new(&app).output().unwrap();
    for o in [native, run] {
        if let Some(msg) = expected.strip_prefix("ERR ") {
            assert!(!o.status.success());
            assert!(String::from_utf8_lossy(&o.stderr).contains(msg), "{o:?}");
        } else {
            assert!(o.status.success(), "{o:?}");
            assert_eq!(String::from_utf8(o.stdout).unwrap(), expected);
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn snapshots() {
    exercise(
        "snap",
        r#"
var a: Array<Int> = [3, 5]
b = a
a = push(a, a[1])
a = set_at(a, 1, a[0])
var d: Dict<String> = {"name": "ทดสอบ"}
old = d
d = put(d, "name", "ok")
var x = old.name
y = x
x += x
print(a,b,d.name,y,x)
print(push(b, 9), set_at(b,0,7), b)
"#,
        "[3, 3, 5] [3, 5] ok ทดสอบ ทดสอบทดสอบ\n[3, 5, 9] [7, 5] [3, 5]\n",
    )
}
#[test]
fn dynamic() {
    exercise(
        "dynamic",
        "var a: Array<Int> = []\nb = [true]\na = push(a, b[0])",
        "ERR expected Int",
    )
}
#[test]
fn typed() {
    exercise(
        "typed",
        include_str!("../examples/collections.tai"),
        "30 65\n[10, 20] [15, 20, 30]\n",
    )
}
#[test]
fn static_rejections() {
    let path = std::env::temp_dir().join(format!("tai-collections-{}.tai", std::process::id()));
    let deep = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
    let long = "1+".repeat(10000) + "1";
    for src in [
        "x: Array<Int> = [1,true]",
        "x: Dict<String> = {\"k\":1}",
        "var d: Dict<Int>={}\nd = put(d,\"k\",false)",
        "var a: Array<Int> = [1]\na = set_at(a, 0, false)",
        "has([], \"x\")",
        "a: Array<Int> = []\nx: Bool = a[0]",
        "fn f(a:Array<Int>) {print(a)}\nf([false])",
        &deep,
        &long,
    ] {
        fs::write(&path, src).unwrap();
        let o = cli().arg("check").arg(&path).output().unwrap();
        assert_eq!(o.status.code(), Some(1), "{o:?}");
    }
    fs::remove_file(path).unwrap()
}

#[test]
fn compact_arrays_preserve_values() {
    exercise(
        "compact",
        r#"
fn inc(i) = i+1
var a: Array = parallel_map(0,3,inc)
snap = a
a = set_at(a,1,"two")
assert_eq(snap,[1,2,3])
assert_eq(a,[1,"two",3])
a = set_at(a,1,2)
assert_eq(a,snap)
var floats = vadd(snap,snap)
original = floats
floats = push(floats,4)
assert_eq(original,[2.0,4.0,6.0])
assert_eq(floats,[2.0,4.0,6.0,4])
assert_eq(dot(snap,original),28.0)
assert_eq(sum(floats),16.0)
var xs = []
xs = push(xs,1)
xs = push(xs,xs[0])
xs = push(xs,"ไทย")
assert_eq(xs,[1,1,"ไทย"])
assert_eq(json_decode(json_encode(xs)),xs)
assert_eq(json_decode(json_encode(original)),original)
assert_eq(csv_encode([snap]),"1,2,3\r\n")
assert_eq(at(matrix([snap]),0,2),f32(3))
assert_eq(parallel_map(0,0,inc),[])
assert_eq(attempt(set_at(snap,3,2)).error,"index out of bounds")
var total = 0
for i in snap { total += i }
print(total, [snap,original], {"k": xs})
"#,
        "6 [[1, 2, 3], [2, 4, 6]] Dict{k: [1, 1, ไทย]}\n",
    )
}

#[test]
fn inferred_array_guard() {
    exercise(
        "guard",
        r#"
fn inc(i) = i+1
source = parallel_map(0,3,inc)
var alias = source
alias = set_at(alias,1,json_decode("true"))
"#,
        "ERR expected Int",
    )
}
