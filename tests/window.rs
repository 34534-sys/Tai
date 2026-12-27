// window_test scenarios. On macOS each runs twice: against AppKit test mode and against the
// portable headless backend (TAI_WINDOW=headless). Elsewhere both runs use headless.
use std::process::{Command, Output};
fn run(src: &str, headless: bool) -> Output {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "tai-window-{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("t.tai");
    std::fs::write(&file, src).unwrap();
    let mut c = if let Some(maker) = std::env::var_os("TAI_MAKER") {
        // The same tests for a program without Rust inside, made by the maker written in Tai.
        let exe = dir.join("own");
        let run = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("run");
        let cpu = std::env::var("TAI_CPU").unwrap_or("arm64".into());
        let mut c = Command::new(maker);
        let o = c.arg(run).arg(cpu).arg(&file).arg(&exe).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
        Command::new("chmod").arg("+x").arg(&exe).status().unwrap();
        Command::new(exe)
    } else {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        c.args(["run"]).arg(&file);
        c
    };
    if headless {
        c.env("TAI_WINDOW", "headless");
    } else {
        c.env_remove("TAI_WINDOW");
    }
    let o = c.output().unwrap();
    let _ = std::fs::remove_dir_all(dir);
    o
}
fn both(src: &str) {
    for headless in [false, true] {
        let o = run(src, headless);
        assert!(
            o.status.success(),
            "headless={headless}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
    }
}
const VERIFY: &str = r#"
fn verify(event: Dict) -> Dict {
    if event.action == "open" { return {"state":1} }
    if event.action == "add" {
        assert_eq(event.state,1)
        assert_eq(event.text,"ไทย ☕")
        return {"rows":[{"id":7,"title":event.text}],"state":2}
    }
    assert_eq(event.state,2)
    assert_eq(event.selected.id,7)
    return {"message":event.selected.title}
}
"#;
#[test]
fn invalid_inputs_are_errors() {
    both(&format!(
        r#"{VERIFY}
cfg = {{"buttons":["add","pick"],"columns":["title"]}}
assert_eq(attempt(window_test(cfg,[{{"action":"pick","row":10}}],verify)).error,"invalid window action or selection")
assert_eq(attempt(window_test(cfg,[{{"action":"pick","row":-2}}],verify)).error,"invalid test row")
assert_eq(attempt(window_test(cfg,[{{"action":"nope"}}],verify)).error,"unknown test button")
assert_eq(attempt(window_test({{"buttons":[]}},[],verify)).error,"provide at least one button and reserve open for startup")
assert_eq(attempt(window_test({{"buttons":["open"]}},[],verify)).error,"provide at least one button and reserve open for startup")
assert_eq(attempt(window_test({{"columns":["x"],"headers":[]}},[],verify)).error,"headers and columns must have equal lengths")
assert_eq(attempt(window_test({{"buttons":["a","a"]}},[],verify)).error,"expected unique nonempty strings for buttons")
"#
    ));
}
#[test]
fn multi_step_flow_with_state_rows_and_selection() {
    both(&format!(
        r#"{VERIFY}
cfg = {{"buttons":["add","pick"],"columns":["title"]}}
actions = [{{"action":"add","text":"ไทย ☕"}},{{"action":"pick","row":0}}]
for i in 0..3 {{
    last = window_test(cfg,actions,verify)
    assert_eq(last.message,"ไทย ☕")
}}
"#
    ));
}
#[test]
fn empty_script_runs_handler_once_with_open() {
    both(
        r#"
fn h(event: Dict) -> Dict {
    assert_eq(event.action,"open")
    assert_eq(event.text,"")
    return {"message":"hi","rows":[]}
}
assert_eq(window_test({},[],h).message,"hi")
"#,
    );
}
#[test]
fn text_defaults_to_current_field() {
    both(
        r#"
fn h(event: Dict) -> Dict {
    if event.action == "open" { return {"text":"seed","state":[]} }
    if event.action == "a" {
        assert_eq(event.text,"seed")
        return {"message":"one"}
    }
    if event.action == "b" {
        assert_eq(event.text,"typed")
        return {"text":"set by handler"}
    }
    assert_eq(event.text,"set by handler")
    return {"message":"done"}
}
last = window_test({"buttons":["a","b","c"]},[{"action":"a"},{"action":"b","text":"typed"},{"action":"c"}],h)
assert_eq(last.message,"done")
"#,
    );
}
#[test]
fn selection_persists_until_rows_change() {
    both(
        r#"
fn h(event: Dict) -> Dict {
    if event.action == "open" { return {"rows":[{"k":"a"},{"k":"b"}]} }
    if event.action == "sel" {
        assert_eq(event.selected.k,"b")
        return {"message":"b"}
    }
    if event.action == "keep" {
        assert_eq(event.selected.k,"b")
        return {"rows":[{"k":"y"},{"k":"z"}]}
    }
    assert_eq(len(event.selected),0)
    return {"message":"cleared"}
}
cfg = {"buttons":["sel","keep","none"],"columns":["k"]}
last = window_test(cfg,[{"action":"sel","row":1},{"action":"keep"},{"action":"none"}],h)
assert_eq(last.message,"cleared")
assert_eq(attempt(window_test(cfg,[{"action":"sel","row":2}],h)).error,"invalid window action or selection")
"#,
    );
}
#[test]
fn row_without_any_rows_is_an_error() {
    both(
        r#"
fn h(event: Dict) -> Dict { return {} }
assert_eq(attempt(window_test({"buttons":["x"]},[{"action":"x","row":0}],h)).error,"invalid window action or selection")
"#,
    );
}

#[test]
fn a_chart_is_shown() {
    both(
        r#"
fn show(event: Dict) -> Dict {
    if event.action == "open" { return {"message": "x"} }
    return {"chart": chart("bar", ["ก", "ข"], [1, -2], title = "ยอด"), "rows": [{"n": 1}]}
}
cfg = {"buttons": ["draw"], "columns": ["n"], "chart": true}
assert(has(window_test(cfg, [{"action": "draw"}, {"action": "draw"}], show), "chart"))
none = attempt(window_test({"buttons": ["draw"]}, [{"action": "draw"}], show))
assert_eq(none.error, "the window has no room for a chart, add \"chart\": true to its config")
"#,
    )
}
