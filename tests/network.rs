use std::{fs, process::Command};
#[test]
fn sequential_and_dataframe_training() {
    let path = std::env::temp_dir().join(format!("tai-network-{}.tai", std::process::id()));
    let cli = env!("CARGO_BIN_EXE_tai");
    fs::write(
        &path,
        r#"
fn infer_net(model: Model, x: DataFrame) -> Tensor = predict(model, x)
data = dataframe({"i":[4,1,3,2,0], "v":[2,9,4,1,8], "label":[0,1,0,1,0]})
rows = data |> filter(i > 0) |> arrange(i)
x = rows |> select(i,v)
y = rows |> select(label)
xs = tensor([[1,9],[2,1],[3,4],[4,2]])
ys = tensor([[1],[1],[0],[0]])
seed(42)
a = sequential([dense(2,3),tanh(),dense(3,1),sigmoid()])
train(a,x,y,epochs=4,batch_size=3)
seed(42)
b = sequential([dense(2,3),tanh(),dense(3,1),sigmoid()])
b |> train(xs,ys,epochs=4,batch_size=3)
assert_eq(infer_net(a,x),predict(b,xs))
assert_eq(predict(a,xs),predict(a,x))
assert(!attempt(train(a, dataframe({"x":[1,2],"y":["a","b"]}), [1,0])).ok)
assert_eq(infer_net(a,x),predict(b,xs))
assert_eq(predict(lm([0,1,2],[1,3,5]),3),7.0)
"#,
    )
    .unwrap();
    let out = Command::new(cli).arg("run").arg(&path).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for bad in [
        "train(a,x,y,epochs=3,epochs=1)",
        "train(a,x,y,epochs=3,5)",
        "train(a,epochs=1)",
    ] {
        fs::write(&path, bad).unwrap();
        let out = Command::new(cli).arg("check").arg(&path).output().unwrap();
        assert!(!out.status.success());
        let msg = String::from_utf8_lossy(&out.stderr);
        assert!(
            msg.contains("option") || msg.contains("expected train"),
            "{msg}"
        );
    }
    fs::remove_file(path).unwrap();
}
#[test]
fn model_files_say_what_they_are() {
    let dir = std::env::temp_dir().join(format!("tai-model-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let run = |source: &str| {
        fs::write(dir.join("main.tai"), source).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_tai"));
        let out = command.args(["run", "main.tai"]).current_dir(&dir).output();
        let out = out.unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let made = run("save(sequential([dense(2, 1)]), \"a.model\")\nload(\"a.model\")");
    assert!(made.0, "{}", made.1);
    let model = fs::read(dir.join("a.model")).unwrap();
    assert_eq!(
        &model[..8],
        b"TAI-NN\0\x01",
        "files of Tai 0.2 must stay readable"
    );
    let mut newer = model.clone();
    newer[7] = 2;
    for (bytes, reason) in [
        (newer, "a.model has model format 2, this Tai reads format 1"),
        (b"name,score\n".to_vec(), "a.model is not a Tai model file"),
        (model[..5].to_vec(), "invalid model"),
        (model[..20].to_vec(), "invalid model"),
    ] {
        fs::write(dir.join("a.model"), bytes).unwrap();
        let (ok, error) = run("load(\"a.model\")");
        assert!(!ok && error.contains(reason), "{reason}: {error}");
    }
    fs::remove_dir_all(dir).unwrap();
}
