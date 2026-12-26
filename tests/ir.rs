use std::{fs, process::Command};
fn compare(src: &str, label: &str, expected: Result<&str, &str>) {
    let dir = std::env::temp_dir().join(format!("tai-ir-{label}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("input.tai");
    let app = dir.join("app");
    fs::write(&file, src).unwrap();
    let cli = env!("CARGO_BIN_EXE_tai");
    let built = Command::new(cli)
        .arg("build")
        .arg(&file)
        .arg("--native")
        .arg("--release")
        .arg("-o")
        .arg(&app)
        .output()
        .unwrap();
    assert!(built.status.success(), "{built:?}");
    let reference = Command::new(cli).arg("run").arg(&file).output().unwrap();
    let native = Command::new(app).output().unwrap();
    assert_eq!(
        native.stdout, reference.stdout,
        "{label}: {native:?}, {reference:?}"
    );
    for result in [native, reference] {
        match expected {
            Ok(out) => {
                assert!(result.status.success());
                assert_eq!(String::from_utf8_lossy(&result.stdout), out)
            }
            Err(msg) => {
                assert_eq!(result.status.code(), Some(1));
                assert!(
                    String::from_utf8_lossy(&result.stderr).contains(msg),
                    "{result:?}"
                )
            }
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn no_speculation() {
    compare(
        r#"
var x = 4
for i in 3..2 { x += i; unused = 1 / 0 }
if false && 1/0 == 0 { x += 100 }
for i in 0..50 {
    old = x
    x = i
    x += old
}
print(x)
"#,
        "empty",
        Ok("1229\n"),
    )
}
#[test]
fn unused_division() {
    compare(
        "var s = 0.0\nfor i in 0..64 { s += 1.0; unused = 1.0 / 0.0 }",
        "div",
        Err("division by zero"),
    )
}
#[test]
fn unused_overflow() {
    compare(
        "var x = 0\nfor i in 0..100 { x += 1; unused = 9223372036854775807 + i }",
        "overflow",
        Err("integer overflow"),
    )
}
#[test]
fn fit() {
    let result = Command::new(env!("CARGO_BIN_EXE_tai"))
        .args(["run", "examples/regression.tai"])
        .output()
        .unwrap();
    assert!(result.status.success());
    let stdout = String::from_utf8(result.stdout).unwrap();
    let values: Vec<f64> = stdout
        .lines()
        .map(|l| l.split_whitespace().last().unwrap().parse().unwrap())
        .collect();
    assert_eq!(values.len(), 4);
    // Independent least-squares solution for this fixed dataset.
    for (actual, expected) in values.iter().zip([1.98, 1.04, 0.0072, 10.94]) {
        assert!((actual - expected).abs() < 1e-10)
    }
}
