use std::{fs, process::Command};
fn tai() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tai"))
}
#[test]
fn streaming_and_eager_agree() {
    let root = std::env::temp_dir().join(format!("tai-stream-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let input = root.join("main.tai");
    let exe = root.join("scan");
    fs::write(&input,r#"
fn plan(x: CsvScan) -> CsvScan {
    return x |> select(key, price, qty) |> filter(price >= 2)
        |> mutate(amount = price * qty) |> group_by(key)
}
source = scan_csv("missing.csv")
assert(!attempt(source |> summarize(n=count())).ok)
for path in ["0.csv","1.csv","4095.csv","4096.csv","4097.csv","8192.csv","8205.csv"] {
    original = read_csv(path)
    lazy = scan_csv(path)
    a = original |> filter(price >= 2)
        |> mutate(amount = price * qty) |> group_by(key)
        |> summarize(total=sum(amount), low=min(price), high=max(price), n=count(), avg=mean(price))
    b = plan(lazy) |> summarize(total=sum(amount), low=min(price), high=max(price), n=count(), avg=mean(price))
    assert_eq(a,b)
    m = original |> group_by(key,qty) |> summarize(n=count(),s=sum(price))
    assert_eq(m,lazy |> group_by(key,qty) |> summarize(n=count(),s=sum(price)))
    assert_eq(sum(m.n),f64(nrow(original)))
    
    assert_eq((lazy |> summarize(n=count())).n[0],nrow(original))
    assert_eq((lazy |> filter(price < 0) |> summarize(n=count())).n[0],0)
}
typed = scan_csv_as("late.csv",{"key":"String","price":"Float64"})
late = typed |> group_by(key) |> summarize(n=count(),total=sum(price))
assert_eq(late.key,["1","01"])
assert_eq(late.n,[4096,1])
assert_eq(late.total,[4096.0,2.5])
assert(contains(attempt(scan_csv("late.csv") |> summarize(n=count())).error,"4098"))
blank = scan_csv("blank.csv") |> group_by(note) |> summarize(n=count(),total=sum(price))
assert_eq(blank.note,["","x"])
assert_eq(blank.n,[5000,1])
assert_eq(blank.total,[7500.0,2.5])
projected = scan_csv("late.csv") |> select(key) |> summarize(n=count())
assert_eq(projected.n,[4097])
assert(!attempt(scan_csv("bad.csv") |> select(key) |> summarize(n=count())).ok)
assert(!attempt(scan_csv("1.csv") |> select(unknown) |> summarize(n=count())).ok)
assert(!attempt(scan_csv_as("1.csv",{"price":"Bool"}) |> summarize(n=count())).ok)
pairs = dataframe({"a":["x-y","x","x-y"],"b":["z","y-z","z"]})
g = pairs |> group_by(a,b) |> summarize(n=count())
assert_eq(g.n,[2,1])
assert(!attempt(pairs |> group_by(a,a)).ok)
print("ok")
"#).unwrap();
    let mut data = String::from("key,price,qty,comment\r\n");
    for i in 0..=8205 {
        if [0, 1, 4095, 4096, 4097, 8192, 8205].contains(&i) {
            fs::write(root.join(format!("{i}.csv")), &data).unwrap();
        }
        let note = if i == 4095 {
            "\"ไทย,\r\nทดสอบ\""
        } else {
            "plain"
        };
        data.push_str(&format!("g{},{},{},{note}\r\n", i % 17, i % 11, i % 9));
    }
    fs::write(
        root.join("late.csv"),
        format!("key,price\n{}01,2.5\n", "1,1\n".repeat(4096)),
    )
    .unwrap();
    // A quote makes the first records go one by one, the others are read together.
    fs::write(
        root.join("blank.csv"),
        format!("price,note\n\"1.5\",\n{}2.5,x\n", "1.5,\n".repeat(4999)),
    )
    .unwrap();
    fs::write(root.join("bad.csv"), "key,price\na,2\nb\n").unwrap();
    let build = tai()
        .arg("build")
        .arg(&input)
        .arg("--native")
        .args(["--release", "-o"])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    for output in [
        tai()
            .current_dir(&root)
            .arg("run")
            .arg(&input)
            .output()
            .unwrap(),
        Command::new(&exe)
            .current_dir(&root)
            .env_clear()
            .output()
            .unwrap(),
    ] {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"ok\n");
    }
    fs::remove_dir_all(root).unwrap();
}
