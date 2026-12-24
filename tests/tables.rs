//! The rules for missing values, sorting, broken files and keeping tables in SQLite,
//! the same in `tai run` and in both kinds of built program.
use std::{fs, path::Path, process::Command};

const PROGRAM: &str = r#"
d = read_csv_as("gap.csv", {"n":"Int?", "x":"Float64?", "s":"String?"})
fn ids(t) = t.id
// A row with a missing value never passes a filter, not even `!=`.
assert_eq(ids(d |> filter(n > 1)), [3, 5])
assert_eq(ids(d |> filter(n != 3)), [1, 5])
assert_eq(ids(d |> filter(s == "ก")), [1, 4])
assert_eq(ids(d |> filter(s != "ก")), [3, 5])
assert(!attempt(d |> filter(n == na())).ok)
// Missing values come last in both directions, and equal rows keep their order.
assert_eq(ids(d |> arrange(n)), [1, 3, 5, 2, 4])
assert_eq(ids(d |> arrange(desc(n))), [5, 3, 1, 2, 4])
assert_eq(ids(d |> arrange(s, desc(x))), [4, 1, 5, 3, 2])
assert_eq(ids(d |> arrange(desc(s), id)), [3, 5, 1, 4, 2])
assert_eq((dataframe({"z":[0.0, -0.0, -1.0], "i":[2, 1, 3]}) |> arrange(z)).i, [3, 2, 1])
assert_eq((dataframe({"z":[0.0, -0.0, -1.0], "i":[2, 1, 3]}) |> arrange(z, i)).i, [3, 1, 2])
// NaN has no place among numbers, so it is last like a missing value.
huge = 1e308 * 10.0
for z in [[2.0, huge - huge, 1.0, huge], [2, huge - huge, 1, na()]] {
    odd = dataframe({"z": z, "i": [1, 2, 3, 4]}) |> head(3)
    assert_eq((odd |> arrange(z)).i, [3, 1, 2])
    assert_eq((odd |> arrange(desc(z))).i, [1, 3, 2])
}
assert_eq((dataframe({"desc":[2, 1]}) |> arrange(desc)).desc, [1, 2])
assert_eq((dataframe({"desc":[1, 2]}) |> arrange(desc(desc))).desc, [2, 1])
assert(!attempt(dataframe({"a":[1, "x"]}) |> arrange(desc(a))).ok)
assert(!attempt(d |> arrange(desc(nothing))).ok)
// What is calculated from a missing value is missing.
t = d |> mutate(y = x * 2) |> mutate(z = n + n) |> mutate(w = n * x)
assert_eq(t.y, [1.0, 9.0, na(), 5.0, 3.0])
assert_eq(t.w, [0.5, na(), na(), na(), 7.5])
// Whole numbers stay whole beside missing ones, and one decimal makes them all decimals.
assert_eq(json_encode(t.z), "[2,null,6,null,10]")
assert_eq((d |> mutate(h = n / 2)).h, [0, na(), 1, na(), 2])
assert_eq((d |> drop_na(n) |> mutate(h = n / 2)).h, [0, 1, 2])
assert_eq((dataframe({"m":[5, 2.5, na()]}) |> mutate(h = m / 2)).h, [2.5, 1.25, na()])
assert_eq((d |> fill_na(n, 0)).n, [1, 0, 3, 0, 5])
assert_eq((d |> fill_na(x, 0)).x, [0.5, 4.5, 0.0, 2.5, 1.5])
assert_eq((d |> fill_na(n, 0.0) |> mutate(h = n / 2)).h, [0.5, 0.0, 1.5, 0.0, 2.5])
assert_eq((d |> filter(n > 1) |> mutate(y = x * 2)).y, [na(), 3.0])
// A summary does not guess what a missing value stands for.
assert(contains(attempt(d |> summarize(s = sum(x))).error, "drop_na"))
assert(contains(attempt(sum(d.x)).error, "drop_na"))
assert_eq((d |> drop_na(x) |> summarize(s = sum(x), c = count())).s, [9.0])
assert_eq((d |> fill_na(x, 0.0) |> summarize(m = mean(x))).m, [1.8])
assert(contains(attempt(d |> group_by(s) |> summarize(c = count())).error, "drop_na"))

fn problem(name) = attempt(read_csv(name)).error
assert(contains(problem("empty_cell.csv"), "record 3, column 'a': missing number"))
assert(contains(problem("short.csv"), "missing field at record 3"))
assert(contains(problem("long.csv"), "extra field at record 2"))
assert(contains(problem("open_quote.csv"), "unclosed quote at record 2"))
assert(contains(problem("encoding.csv"), "record 2 is not UTF-8"))
assert(contains(problem("nothing.csv"), "header"))
q = read_csv("quotes.csv")
assert_eq(q.a, ["ก, ข", "พูด \"ดี\"", "สอง\r\nบรรทัด", ""])
assert_eq(q.b, [1, 2, 3, 4])
q |> write_csv("again.csv")
assert_eq(read_csv("again.csv"), q)

var db = db_open("shop.sqlite")
assert_eq(db_write(db, "d", d), 5)
assert_eq(db_frame(db, "SELECT * FROM d", []), d)
assert_eq(db_write(db, "odd \"name\"", d |> filter(n > 1) |> select(id)), 2)
assert_eq(db_query(db, "SELECT sum(id) AS s FROM \"odd \"\"name\"\"\"", [])[0].s, 8)
assert(!attempt(db_write(db, "d", d)).ok)
// A table that cannot be kept whole is not kept at all.
assert(!attempt(db_write(db, "bad", dataframe({"a":[1, [2]]}))).ok)
assert(!attempt(db_write(db, "bad", dataframe({"a":[1.0, 1e308 * 10.0]}))).ok)
assert_eq(db_query(db, "SELECT count(*) AS c FROM sqlite_master", [])[0].c, 2)
fn rows_of(db) = db_query(db, "SELECT count(*) AS c FROM d", [])[0].c
db_begin(db)
db_execute(db, "DELETE FROM d WHERE id > 1", [])
assert(!attempt(db_write(db, "d", d)).ok)
assert_eq(rows_of(db), 1)
db_rollback(db)
assert_eq(rows_of(db), 5)
// A copy keeps what the original loses.
db_execute(db, "VACUUM INTO ?", ["backup.sqlite"])
db_execute(db, "DELETE FROM d", [])
db_begin(db)
db_execute(db, "INSERT INTO d(id) VALUES (9)", [])
db_close(db)
db = db_open("shop.sqlite")
assert_eq(rows_of(db), 0)
db_close(db)
copy = db_open("backup.sqlite")
assert_eq(db_frame(copy, "SELECT * FROM d", []), d)
db_close(copy)
print("ok")
"#;

fn files(dir: &Path) {
    let write = |name: &str, bytes: &[u8]| fs::write(dir.join(name), bytes).unwrap();
    write(
        "gap.csv",
        "id,n,x,s\r\n1,1,0.5,ก\r\n2,,4.5,\r\n3,3,NA,ข\r\n4,NA,2.5,ก\r\n5,5,1.5,ข\r\n".as_bytes(),
    );
    write("empty_cell.csv", b"a\n1\n\n2\n");
    write("short.csv", b"a,b\n1,2\n3\n");
    write("long.csv", b"a,b\n1,2,3\n");
    write("open_quote.csv", b"a,b\n1,\"x\n");
    write("encoding.csv", b"a\n\xa1\xa2\n");
    write("nothing.csv", b"");
    write(
        "quotes.csv",
        "\u{feff}a,b\r\n\"ก, ข\",1\r\n\"พูด \"\"ดี\"\"\",2\r\n\"สอง\r\nบรรทัด\",3\r\n\"\",4"
            .as_bytes(),
    );
}
fn passes(name: &str, build: Option<&[&str]>) {
    let dir = std::env::temp_dir().join(format!("tai-tables-{name}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    files(&dir);
    // Native programs with SQLite need macOS, so elsewhere they stop before the database.
    let native = build.is_some_and(|flags| flags.contains(&"--native"));
    let (tables, _) = PROGRAM.split_once("\nvar db = ").unwrap();
    let program = if native && !cfg!(target_os = "macos") {
        format!("{tables}\nprint(\"ok\")\n")
    } else {
        PROGRAM.into()
    };
    fs::write(dir.join("main.tai"), program).unwrap();
    let tai = env!("CARGO_BIN_EXE_tai");
    let mut command = Command::new(tai);
    if let Some(flags) = build {
        let made = Command::new(tai)
            .current_dir(&dir)
            .args(["build", "main.tai", "-o", "program"])
            .args(flags)
            .output()
            .unwrap();
        assert!(
            made.status.success(),
            "{}",
            String::from_utf8_lossy(&made.stderr)
        );
        command = Command::new(dir.join("program"));
    } else {
        command.args(["run", "main.tai"]);
    }
    let out = command.current_dir(&dir).output().unwrap();
    assert_eq!(
        (
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
        ("ok\n".into(), "".into())
    );
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn run() {
    passes("run", None)
}
#[test]
fn built() {
    passes("built", Some(&[]))
}
#[test]
fn native() {
    passes("native", Some(&["--native"]))
}
