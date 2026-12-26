use std::{fs, process::Command};
fn tai() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tai"))
}
#[test]
fn dataframe_pipeline() {
    let dir = std::env::temp_dir().join(format!("tai-frame-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("test.tai");
    let app = dir.join("test");
    fs::write(dir.join("sales.csv"),"\u{feff}name,price,code,description\r\nb,10,001,\"ok, test\"\r\na,20,002,\"a\"\"b\"\r\nb,50.5,003,\"ไทย\nดี\"\r\na,70,004,plain").unwrap();
    fs::write(dir.join("empty.csv"), "name,price\n").unwrap();
    fs::write(dir.join("missing.csv"), "name,price\na,30\nb,\n").unwrap();
    fs::write(dir.join("bad.csv"), "name,price\na,30\nb\n").unwrap();
    fs::write(dir.join("duplicate.csv"), "x,x\n1,2\n").unwrap();
    fs::write(&input,r#"
fn seq_id(i:Int) -> Int = i
fn mod_id(i:Int) -> Int = i % 2
seqdf = dataframe({"id":parallel_map(0, 10003, seq_id), "g":parallel_map(0, 10003, mod_id)})
span = seqdf |> filter(id >= 65) |> filter(id < 9002) |> head(8201)
assert_eq(nrow(span),8201)
fn avg_view(t:DataFrame) -> Float64 = mean(t.id)
assert_eq(avg_view(span),4165.0)
assert_eq(mean(span["id"]),4165.0)
assert_eq(sum(span.id),34157165.0)
sparse = span |> filter(g == 0)
copied = sparse.id
assert_eq(mean(sparse.id),mean(copied))
assert_eq(sum(sparse["id"]),sum(copied))
no_rows = span |> head(0)
assert_eq(sum(no_rows.id),0.0)
assert_eq(attempt(mean(no_rows.id)).error,"expected non-empty numeric array")
assert_eq(attempt(sum(span.unknown)).error,"missing column 'unknown', the table has g, id")
ordered = dataframe({"i":[3,2,1,0],"v":[-1.0,1.0,1.0,2.0]}) |> arrange(i)
assert_eq(mean(ordered.v),0.75)
bad_view = dataframe({"i":[0,1,2,3],"v":[0.0,1.0,sqrt(-1),2.0]}) |> filter(i > 0)
assert_eq(attempt(mean(bad_view.v)).error,"non-finite number at index 1")
obj = {"id":[1,2,3]}
assert_eq(sum(obj.id),6.0)
assert_eq(mean(obj["id"]),2.0)
assert_eq((span |> head(3)).id,[65,66,67])
assert_eq((span |> filter(id >= 8264)).id,[8264,8265])
assert_eq(nrow(span |> filter(id > 9000)),0)
assert_eq((span |> filter(g == 0) |> head(3)).id,[66,68,70])
assert_eq((span |> group_by(g) |> summarize(n=count())).n,[4101,4100])
assert_eq((span |> arrange(g) |> head(3)).id,[66,68,70])
assert_eq((span |> mutate(next_id = id + 1) |> head(2)).next_id,[66,67])
assert_eq(nrow(seqdf |> head(0)),0)
assert_eq(nrow(seqdf |> filter(id >= 0)),10003)
fn size(df:DataFrame) -> Int = nrow(df)
df = read_csv("sales.csv")
assert_eq(size(df),4)
assert_eq(ncol(df),4)
assert_eq(names(df),["name","price","code","description"])
assert_eq(df.code[0],"001")
assert_eq(df.description[1],"a\"b")
assert_eq(df["description"][2],"ไทย\nดี")
threshold = 10
keep = df |> filter(price > threshold) |> select(price,name)
assert_eq(keep.price,[20.0,50.5,70.0])
assert_eq(mean(keep.price),140.5/3.0)
assert_eq(len(keep),3)
assert_eq((keep |> filter(name == "b")).price,[50.5])
out = keep
   |> group_by(name)
   |> summarize(n = count(), total = sum(price), avg = mean(price), lo = min(price), hi = max(price))
   |> arrange(name)
assert_eq(out.name,["a","b"])
assert_eq(out.n,[2,1])
assert_eq(out.total,[90.0,50.5])
assert_eq(out.avg,[45.0,50.5])
assert_eq(out.lo,[20.0,50.5])
assert_eq(out.hi,[70.0,50.5])
assert_eq(df.name,["b","a","b","a"])
assert_eq((df |> arrange(name) |> head(2)).price,[20.0,70.0])
empty = read_csv("empty.csv") |> group_by(name) |> summarize(n=count(), amount=sum(price))
assert_eq(nrow(empty),0)
assert_eq(ncol(empty),3)
a = dataframe({"id":[2,1,2], "x":[1,2,3]})
var x = a.x
x = set_at(x,0,100)
assert_eq(a.x,[1,2,3])
computed = a |> filter(x > 1) |> mutate(product = id * x) |> mutate(rate = product / 2.0)
assert_eq(computed.product,[2,6])
assert_eq(computed.rate,[1.0,3.0])
path = args()[0]
df |> write_csv(path)
copy = read_csv(path)
assert_eq(copy.description,df.description)
assert_eq(copy.price,df.price)
assert(attempt(write_csv(df,path)).ok == false)
assert_eq((a |> group_by(id) |> summarize(s=sum(x))).s,[4,2])
assert_eq((a |> filter(id < 0) |> summarize(n=count(),s=sum(x))).n,[0])
assert_eq(read_csv("missing.csv").price,[30,na()])
assert_eq(attempt(read_csv_as("missing.csv",{"name":"String","price":"Int"})).error,"CSV record 3, column 'price': missing number, use read_csv_as or scan_csv_as with \"Int?\" or \"Float64?\"")
assert_eq(attempt(read_csv("bad.csv")).error,"missing field at record 3: it has 1, the header has 2")
assert_eq(attempt(read_csv("duplicate.csv")).error,"empty or duplicate header 'x'")
assert_eq(attempt(df |> select(unknown)).error,"missing column 'unknown', the table has name, price, code, description")
assert_eq(attempt(dataframe({"x":[1],"y":[1,2]})).error,"length mismatch in 'y': it has 2 values, 'x' has 1")
assert_eq(attempt(dataframe({"i":[9223372036854775807,1]}) |> summarize(t=sum(i))).error,"integer overflow")
fn seq18(i: Int) -> Int = i % 999
large = parallel_map(0, 262161, seq18)
table18 = dataframe({"x":large,"y":large})
set_workers(1)
one18 = table18 |> mutate(p = x * y) |> mutate(r = p / 2.0) |> mutate(q = r - p) |> filter(x >= 500)
set_workers(cpu_count())
many18 = table18 |> mutate(p = x * y) |> mutate(r = p / 2.0) |> mutate(q = r - p) |> filter(x >= 500)
assert_eq(one18,many18)
assert_eq(many18.x[0],500)
assert_eq(many18.q[0],-125000.0)
assert_eq(nrow(table18 |> filter(x < 0)),0)
assert_eq(nrow(table18 |> filter(x <= 998)),262161)
assert_eq(nrow(table18 |> filter(x == 0)),263)
assert_eq(nrow(table18 |> filter(x != 0)),261898)
assert_eq(nrow(table18 |> filter(x > 997)),262)
assert_eq(attempt(table18 |> mutate(v = x / y)).error,"column 'v', source index 0: division by zero")
assert_eq(attempt(table18 |> mutate(v = x * 9223372036854775807)).error,"column 'v', source index 2: integer overflow")
assert_eq(attempt(table18 |> mutate(v = x / 0.0)).error,"column 'v', source index 0: division by zero")
assert_eq(nrow(table18 |> filter(x > 0) |> mutate(v = x % y)),261898)
print("ok")
"#).unwrap();
    let build = tai()
        .arg("build")
        .arg(&input)
        .arg("--native")
        .args(["--release", "-o"])
        .arg(&app)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    for o in [
        tai()
            .current_dir(&dir)
            .arg("run")
            .arg(&input)
            .arg("vm.csv")
            .output()
            .unwrap(),
        Command::new(&app)
            .arg("native.csv")
            .current_dir(&dir)
            .env_clear()
            .output()
            .unwrap(),
    ] {
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(o.stdout, b"ok\n");
    }
    for case in [
        "x = read_csv(1)",
        "df |> filter(price = 3)",
        "df |> summarize(t = bad(price))",
        "1 |> head(3)",
    ] {
        fs::write(&input, case).unwrap();
        assert!(
            !tai()
                .arg("check")
                .arg(&input)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    fs::remove_dir_all(dir).unwrap();
}
