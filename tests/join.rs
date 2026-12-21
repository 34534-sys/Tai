use std::{fs, process::Command};
fn tai() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tai"))
}
#[test]
fn joins_and_nulls() {
    let dir = std::env::temp_dir().join(format!("tai-join-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("main.tai");
    let exe = dir.join("join");
    fs::write(
        dir.join("facts.csv"),
        format!("id,x\n{}1,3\n2,NA\n,5\n3,\n", "1,2\n".repeat(4096)),
    )
    .unwrap();
    fs::write(
        &file,
        r#"
left = dataframe({"id":[2,1,3,na(),1],"v":[7,8,9,10,11],"country":["x","y","z","x","x"]})
right = dataframe({"id":[1,1,2,na()],"v":[20,30,40,50],"country":["y","y","x","x"]})
inner = left |> inner_join(right,id)
assert_eq(inner.v,[7,8,8,11,11])
assert_eq(inner.v_right,[40,20,30,20,30])
assert_eq(inner.country_right,["x","y","y","y","y"])
assert_eq((left |> semi_join(right,id)).v,[7,8,11])
assert_eq((left |> anti_join(right,id)).v,[9,10])
assert_eq((left |> inner_join(right,id,country)).v,[7,8,8])
assert_eq(inner_join(left,right,["id","country"]).v,[7,8,8])
both = left |> left_join(right,id,country)
assert_eq(both.v_right,[40,20,30,na(),na(),na()])
assert_eq((both |> drop_na(v_right)).v_right,[40,20,30])
assert_eq((both |> fill_na(v_right,0)).v_right,[40,20,30,0,0,0])
assert(is_na(both.v_right[3]))
assert(!is_na(0))
assert_eq(json_encode([na()]),"[null]")
assert_eq(nrow(left |> inner_join(right |> head(0),id)),0)
assert_eq(nrow(left |> left_join(right |> head(0),id)),5)
assert_eq((left |> filter(v > 7) |> inner_join(right |> head(1),id)).v,[8,11])
assert(!attempt(left |> inner_join(right,id,id)).ok)
assert(!attempt(left |> inner_join(right,missing)).ok)
schema = {"id":"Int?", "x":"Int?"}
facts = read_csv_as("facts.csv",schema)
assert(is_na(facts.id[4098]))
assert_eq(nrow(facts |> drop_na(x)),4098)
assert(!attempt(facts |> summarize(total=sum(x))).ok)
scan = scan_csv_as("facts.csv",schema)
result = scan |> left_join(right,id) |> fill_na(x,0) |> fill_na(v,0)
    |> summarize(n=count(), total=sum(x), qty=sum(v))
assert_eq(result.n,[8197])
assert_eq(result.total,[16395])
assert_eq(result.qty,[204890])
assert_eq((scan |> semi_join(right,id) |> summarize(n=count())).n,[4098])
assert_eq((scan |> anti_join(right,id) |> summarize(n=count())).n,[2])
assert_eq((scan |> inner_join(right,id) |> summarize(n=count())).n,[8195])
assert_eq((scan |> drop_na(x) |> summarize(n=count())).n,[4098])
dims = dataframe({"id":[1,1,2], "price":[5,6,7]})
assert_eq((left |> inner_join(dims,id)).price,[7,5,6,5,6])
lk = dataframe({"id":[1,1,2,na()], "part":[-1,2,3,3]})
rk = dataframe({"id":[1,1,2], "part":[2,-1,3],"p":[10,20,30]})
assert_eq((lk |> left_join(rk,id,part)).p,[20,10,30,na()])
assert_eq((lk |> anti_join(rk,id,part)).part,[3])
assert_eq((lk |> inner_join(rk,part,id)).p,[20,10,30])
assert_eq((lk |> semi_join(rk,id,part)).part,[-1,2,3])
assert_eq((dims |> left_join(rk,id) |> summarize(t=sum(p))).t,[90])
print("ok")
"#,
    )
    .unwrap();
    let build = tai()
        .arg("build")
        .arg(&file)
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
    for out in [
        tai()
            .current_dir(&dir)
            .arg("run")
            .arg(&file)
            .output()
            .unwrap(),
        Command::new(&exe)
            .current_dir(&dir)
            .env_clear()
            .output()
            .unwrap(),
    ] {
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.stdout, b"ok\n");
    }
    fs::remove_dir_all(dir).unwrap();
}
