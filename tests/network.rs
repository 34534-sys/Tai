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
    newer[7] = 3;
    for (bytes, reason) in [
        (
            newer,
            "a.model has model format 3, this Tai reads formats 1 and 2",
        ),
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
#[test]
fn a_mistake_in_a_web_page_is_told_to_its_owner_only() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::{Command, Stdio};
    let file = std::env::temp_dir().join(format!("tai-web-{}.tai", std::process::id()));
    // The function has no types.
    let src = "fn page(req) {
    if req.path == \"/text\" { return \"hello\" }
    if req.path == \"/zero\" { return text_response(200, str(1 / 0)) }
    return text_response(200, \"hi\")
}
serve_n(0, 3, page)
";
    std::fs::write(&file, src).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_tai"))
        .arg("run")
        .arg(&file)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut log = BufReader::new(child.stderr.take().unwrap());
    let mut first = String::new();
    log.read_line(&mut first).unwrap();
    let port: u16 = first.trim().rsplit(':').next().unwrap().parse().unwrap();
    let get = |path: &str| {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").unwrap();
        let mut all = String::new();
        s.read_to_string(&mut all).unwrap();
        all
    };
    assert!(get("/").ends_with("\r\n\r\nhi"));
    for path in ["/text", "/zero"] {
        let got = get(path);
        assert!(got.starts_with("HTTP/1.1 500 "), "{got}");
        assert!(got.ends_with("{\"error\":500}"), "{got}");
    }
    assert!(child.wait().unwrap().success());
    let mut rest = String::new();
    log.read_to_string(&mut rest).unwrap();
    assert!(
        rest.contains("GET /text: the function must give json_response"),
        "{rest}"
    );
    assert!(
        rest.contains("GET /zero: line 3: division by zero"),
        "{rest}"
    );
    std::fs::remove_file(file).unwrap();
}
/// The model comes from PyTorch and the numbers from ONNX Runtime, see scripts/check_onnx.py.
#[test]
fn onnx_models_predict_and_do_nothing_else() {
    let dir = std::env::temp_dir().join(format!("tai-onnx-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let model = include_bytes!("models/branches.onnx");
    fs::write(dir.join("a.onnx"), model).unwrap();
    fs::write(dir.join("cut.onnx"), &model[..model.len() - 9]).unwrap();
    fs::write(dir.join("text.onnx"), "a text").unwrap();
    let source = r#"
var xs: Array<Float64> = []
for i in 0..288 { xs = push(xs, f64(i % 7) / 7.0) }
x = reshape(tensor(xs), [1, 3, 12, 8])
model = load_onnx("a.onnx")
print(model)
y = predict(model, x)
want = [0.20364113, 0.19154508, 0.15142755, 0.14109077, 0.13990538, 0.17239004]
for i, w in want { assert(abs(tensor_at(y, [0, 0, i]) - w) < 0.000001) }
print(shape(y))
print(attempt(predict(model, tensor([1]))).ok, attempt(save(model, "b")).error)
print(attempt(train(model, x, y)).error)
print(attempt(load_onnx("cut.onnx")).error)
print(attempt(load_onnx("text.onnx")).ok, attempt(load("a.onnx")).error)
"#;
    fs::write(dir.join("main.tai"), source).unwrap();
    let wanted = "Model(ONNX, input [1, 3, 12, 8], 18 operations, 958 parameters)\n[1, 24, 6]\n\
         false save cannot use a model from ONNX, it only predicts\n\
         train cannot use a model from ONNX, it only predicts\n\
         cut.onnx: the file is damaged\n\
         false a.onnx is not a Tai model file\n";
    for mode in ["off", "always"] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tai"));
        let out = command
            .args(["run", "main.tai"])
            .current_dir(&dir)
            .env("TAI_JIT", mode)
            .output();
        let out = out.unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            wanted,
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    fs::remove_dir_all(dir).unwrap();
}
