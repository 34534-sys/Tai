use std::{fs, path::PathBuf, process::Command};
struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tai-io-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn tai(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        c.current_dir(&self.0);
        c
    }
    fn compare(&self, src: &str, args: &[&str], expected: &str) {
        fs::write(self.0.join("test.tai"), src).unwrap();
        let out = self
            .tai()
            .args(["build", "test.tai", "--native", "--release", "-o", "app"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let mut native = Command::new(self.0.join("app"));
        native.current_dir(&self.0);
        for o in [
            self.tai()
                .args(["run", "test.tai"])
                .args(args)
                .output()
                .unwrap(),
            native.args(args).output().unwrap(),
        ] {
            assert!(o.status.success(), "{o:?}");
            assert_eq!(String::from_utf8(o.stdout).unwrap(), expected)
        }
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn unicode_and_errors() {
    let d = Temp::new("errors");
    d.compare(r#"
print(join(split(trim(args()[0]), ","), "|"))
print(upper("Tai"), lower("HELLO"), contains("สวัสดี", "ดี"))
print(parse_int("-42"), parse_float("1.25e2"))
print(attempt(1 / 0).error, attempt(9223372036854775807 + 1).error)
print(attempt(fail("bad")).error, attempt(read_text("missing")).ok)
print(attempt(json_decode("bad")).ok,attempt(parse_float("NaN")).ok)
print(attempt(42).value, attempt(1 / 1).ok)
print(false && fail("never"))
"#,&["  ไทย,🚀  "],"ไทย|🚀\nTAI hello true\n-42 125\ndivision by zero integer overflow\nbad false\nfalse false\n42 true\nfalse\n")
}
#[test]
fn encodings() {
    let d = Temp::new("parse");
    fs::write(
        d.0.join("j"),
        r#"{"name":"ภาษาไทย\uD83D\uDE80","a":[1,2.5,null,true],"control":"\n\t\u0000"}"#,
    )
    .unwrap();
    fs::write(
        d.0.join("c"),
        "\u{feff}one,two,three\r\n\"a,b\",\"c\"\"d\",\"e\nf\"\r\n,,\r\n",
    )
    .unwrap();
    d.compare(
        r#"
obj = json_decode(read_text("j"))
print(obj.name, json_encode(obj.a))
print(json_decode(json_encode(obj)) == obj)
rows = csv_decode(read_text("c"))
print(len(rows), len(rows[2]), rows[1][0], rows[1][1])
print(csv_decode(csv_encode(rows)) == rows)
"#,
        &[],
        "ภาษาไทย🚀 [1,2.5,null,true]\ntrue\n3 3 a,b c\"d\ntrue\n",
    )
}
#[test]
fn refuses_overwrite_and_check_is_pure() {
    let d = Temp::new("write");
    fs::write(d.0.join("save.tai"), "write_text(args()[0], \"สวัสดี\")").unwrap();
    assert!(
        d.tai()
            .args(["check", "save.tai"])
            .output()
            .unwrap()
            .status
            .success()
    );
    let run = || {
        d.tai()
            .args(["run", "save.tai", "out.txt"])
            .output()
            .unwrap()
    };
    assert!(run().status.success());
    fs::write(d.0.join("out.txt"), "untouched").unwrap();
    assert_eq!(run().status.code(), Some(1));
    assert_eq!(
        fs::read_to_string(d.0.join("out.txt")).unwrap(),
        "untouched"
    );
}
#[test]
fn invalid_inputs() {
    let d = Temp::new("invalid");
    fs::write(d.0.join("bad.tai"), "json_decode(read_text(\"j\"))").unwrap();
    let deep = "[".repeat(1000) + &"]".repeat(1000);
    for raw in [
        "",
        "01",
        "1e999",
        "1.",
        "[1,]",
        "{\"a\":0,\"a\":1}",
        "true false",
        r#""\udc00""#,
        r#""\ud800\u00ff""#,
        &deep,
    ] {
        fs::write(d.0.join("j"), raw).unwrap();
        let o = d.tai().args(["run", "bad.tai"]).output().unwrap();
        assert_eq!(o.status.code(), Some(1), "{raw}");
    }
    for raw in ["unquoted\"", "\"unterminated", "\"bad\"extra"] {
        fs::write(d.0.join("bad.tai"), "csv_decode(read_text(\"j\"))").unwrap();
        fs::write(d.0.join("j"), raw).unwrap();
        assert_eq!(
            d.tai()
                .args(["run", "bad.tai"])
                .output()
                .unwrap()
                .status
                .code(),
            Some(1)
        )
    }
}
#[test]
fn streaming() {
    let d = Temp::new("stream");
    fs::write(
        d.0.join("input"),
        format!(
            "\u{feff}x,y\r\n1,\"{}\nไทย\"\r2,\"a\"\"b\"\n",
            "x".repeat(9000)
        ),
    )
    .unwrap();
    d.compare(
        r#"
var rows = []
for row in csv_rows("input") { rows = push(rows,row) }
print(rows == csv_decode(read_text("input")), len(rows))
var sum1 = 0
nums: Array<Int> = [1,2,3]
for x in nums { sum1 += x }
print(sum1)
fn first(path: String) -> Array {
    for entry in csv_rows(path) { return entry }
    return []
}
print(join(first("input"), ","))
"#,
        &[],
        "true 3\n6\nx,y\n",
    )
}
