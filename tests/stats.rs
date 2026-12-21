use std::{fs, process::Command};
fn tai() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tai"))
}
#[test]
fn r_reference() {
    let base = std::env::temp_dir().join(format!("tai-stats-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let file = base.join("stats.tai");
    let exe = base.join("stats");
    fs::write(
        &file,
        format!(
            "{}\n{}",
            include_str!("../benchmarks/stats/check.tai"),
            r#"
assert_eq(z,[7,-3,2,9.5,10,10])
assert_eq(mean([10000000000000000.0,3.0,-10000000000000000.0]),1.0)
assert_eq(median([4]),4.0)
assert_eq(median([9,2,4]),4.0)
assert_eq(sd([7,7]),0.0)
assert_eq(lm([10000000000000000.0,10000000000000002.0],[1,5]).slope,2.0)
assert_eq(predict(json_decode(json_encode(model)),5),10.94)
assert_eq(column(csv_decode("a,b\n1,2\n3,4"),"b"),[2.0,4.0])
assert_eq(attempt(mean([])).error,"expected non-empty numeric array")
assert_eq(attempt(sd([1])).error,"sample requires at least two values")
assert_eq(attempt(zscore([1,1])).error,"zscore requires varying data")
assert_eq(attempt(quantile(z,1.1)).error,"probability must be between 0 and 1")
assert_eq(attempt(mean([sqrt(-1)])).error,"non-finite number at index 0")
assert_eq(attempt(lm([0,1],[2])).error,"x and y lengths differ")
assert_eq(attempt(cor([1,1],[3,4])).error,"x must vary")
assert_eq(attempt(column([["x","x"]],"x")).error,"duplicate column 'x'")
assert_eq(attempt(column([["x"],[""]],"x")).error,"invalid number in 'x' at record 2")
"#
        ),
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
    let reference = include_str!("../benchmarks/stats/reference.txt");
    for out in [
        tai().arg("run").arg(&file).output().unwrap(),
        Command::new(&exe).env_clear().output().unwrap(),
    ] {
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8(out.stdout).unwrap();
        assert_eq!(text.split_whitespace().count(), 25);
        assert_eq!(reference.lines().count(), 25);
        for (got, want) in text.split_whitespace().zip(reference.lines()) {
            let (x, y) = (got.parse::<f64>().unwrap(), want.parse::<f64>().unwrap());
            assert!((x - y).abs() < 1e-12, "{got} vs {want}");
        }
    }
    for code in ["mean(2)", "lm([1],false)", "quantile([3])", "predict(1,2)"] {
        fs::write(&file, code).unwrap();
        assert!(
            !tai()
                .arg("check")
                .arg(&file)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    fs::remove_dir_all(base).unwrap();
}
