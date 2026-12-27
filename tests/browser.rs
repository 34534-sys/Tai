// Browser window backend, driven over real TCP. `TAI_WINDOW=browser` selects it on macOS
// (it is the default elsewhere); `TAI_NO_BROWSER=1` keeps tests from launching a browser.
// Every socket read and the process wait have timeouts, so a hung server fails the test.
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
const LIMIT: Duration = Duration::from_secs(20);
struct Window {
    child: Child,
    /// Where the test opener (TAI_BROWSER) records the URL it was given.
    #[cfg_attr(not(unix), allow(dead_code))] // the recording opener is a shell script
    opened: std::path::PathBuf,
    port: u16,
    token: String,
    dir: std::path::PathBuf,
}
impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
struct Reply {
    status: u16,
    head: String,
    body: String,
}
impl Window {
    fn start(src: &str) -> Window {
        Window::launch(src, false, None)
    }
    /// `native`: build the script with `tai build` and run the executable instead.
    /// `opener`: launch-code lifetime in ms; uses a recording TAI_BROWSER (Unix only)
    /// instead of TAI_NO_BROWSER.
    fn launch(src: &str, native: bool, opener: Option<u64>) -> Window {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tai-browser-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("w.tai");
        std::fs::write(&file, src).unwrap();
        let mut command = if native {
            let exe = dir.join("w-native");
            let o = Command::new(env!("CARGO_BIN_EXE_tai"))
                .arg("build")
                .arg(&file)
                .arg("--native")
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            Command::new(exe)
        } else if let Some(maker) = std::env::var_os("TAI_MAKER") {
            // The same tests for a program without Rust inside, made by the maker written in Tai.
            let exe = dir.join("w-own");
            let run = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("run");
            let cpu = std::env::var("TAI_CPU").unwrap_or("arm64".into());
            let mut c = Command::new(maker);
            let o = c.arg(run).arg(cpu).arg(&file).arg(&exe).output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
            Command::new("chmod").arg("+x").arg(&exe).status().unwrap();
            Command::new(exe)
        } else {
            let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
            c.arg("run").arg(&file);
            c
        };
        let opened = dir.join("opened");
        command.env("TAI_WINDOW", "browser");
        match opener {
            None => {
                command.env("TAI_NO_BROWSER", "1");
            }
            Some(ttl) => {
                let script = dir.join("open.sh");
                std::fs::write(
                    &script,
                    format!("#!/bin/sh\nprintf '%s' \"$1\" > '{}'\n", opened.display()),
                )
                .unwrap();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700))
                        .unwrap();
                }
                command
                    .env_remove("TAI_NO_BROWSER")
                    .env("TAI_BROWSER", &script)
                    .env("TAI_WINDOW_LAUNCH_TTL_MS", ttl.to_string());
            }
        }
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stderr = child.stderr.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                let Ok(line) = line else { break };
                let _ = tx.send(line);
            }
        });
        let deadline = Instant::now() + LIMIT;
        let url = loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(line) => {
                    if let Some(url) = line.strip_prefix("Tai window ") {
                        break url.to_owned();
                    }
                }
                Err(_) => {
                    let _ = child.kill();
                    panic!("no window URL on stderr");
                }
            }
        };
        let hint = rx.recv_timeout(LIMIT).unwrap_or_default();
        assert_eq!(hint, "open this URL if no browser appeared");
        let rest = url.strip_prefix("http://127.0.0.1:").expect(&url);
        let (port, token) = rest.split_once("/?t=").expect(&url);
        assert_eq!(token.len(), 32, "{url}");
        assert!(token.bytes().all(|b| b.is_ascii_hexdigit()), "{url}");
        Window {
            child,
            opened,
            port: port.parse().unwrap(),
            token: token.into(),
            dir,
        }
    }
    /// The URL handed to the browser opener.
    #[cfg_attr(not(unix), allow(dead_code))] // the recording opener is a shell script
    fn opened_url(&self) -> String {
        let deadline = Instant::now() + LIMIT;
        loop {
            if let Ok(u) = std::fs::read_to_string(&self.opened)
                && !u.is_empty()
            {
                return u;
            }
            assert!(Instant::now() < deadline, "opener never ran");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn exited(&mut self, within: Duration) -> Option<std::process::ExitStatus> {
        let deadline = Instant::now() + within;
        loop {
            if let Some(s) = self.child.try_wait().unwrap() {
                return Some(s);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }
    fn raw(&self, request: &[u8]) -> Reply {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        s.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
        // The server may answer and close before reading a large body.
        let _ = s.write_all(request);
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        let out = String::from_utf8(out).unwrap();
        let (head, body) = out.split_once("\r\n\r\n").expect(&out);
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        Reply {
            status,
            head: head.to_owned(),
            body: body.to_owned(),
        }
    }
    fn send(&self, method: &str, target: &str, host: &str, extra: &str, body: &str) -> Reply {
        let length = if method == "POST" {
            format!("Content-Length: {}\r\n", body.len())
        } else {
            String::new()
        };
        self.raw(
            format!("{method} {target} HTTP/1.1\r\nHost: {host}\r\n{extra}{length}\r\n{body}")
                .as_bytes(),
        )
    }
    fn get(&self, path: &str) -> Reply {
        let sep = if path.contains('?') { '&' } else { '?' };
        self.send(
            "GET",
            &format!("{path}{sep}t={}", self.token),
            &self.host(),
            "",
            "",
        )
    }
    fn post(&self, path: &str, body: &str) -> Reply {
        self.send(
            "POST",
            path,
            &self.host(),
            &format!(
                "X-Tai-Token: {}\r\nContent-Type: application/json\r\n",
                self.token
            ),
            body,
        )
    }
    fn event(&self, body: &str) -> serde_json::Value {
        let r = self.post("/event", body);
        assert_eq!(r.status, 200, "{}\n{}", r.head, r.body);
        serde_json::from_str(&r.body).unwrap()
    }
    fn close(mut self) -> (bool, String) {
        let r = self.post("/close", "");
        assert_eq!(r.status, 200, "{}", r.body);
        let deadline = Instant::now() + LIMIT;
        let status = loop {
            if let Some(s) = self.child.try_wait().unwrap() {
                break s;
            }
            assert!(
                Instant::now() < deadline,
                "window did not exit after /close"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut out = String::new();
        self.child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        (status.success(), out)
    }
}
const APP: &str = r#"
fn h(event: Dict) -> Dict {
    if event.action == "open" {
        assert_eq(event.text, "")
        assert_eq(len(event.selected), 0)
        return {"message":"สวัสดี", "state":1, "text":"seed"}
    }
    if event.action == "add" {
        assert_eq(event.state, 1)
        return {"rows":[{"id":7,"title":event.text},{"id":8,"title":"b"}], "message":"added", "state":2}
    }
    if event.action == "pick" {
        assert_eq(event.state, 2)
        return {"message":"picked " + str(event.selected.id) + " " + event.selected.title, "state":3}
    }
    assert_eq(len(event.selected), 0)
    return {"message":"none", "state":event.state}
}
last = window({"title":"ทดสอบ","label":"ชื่อ","placeholder":"พิมพ์","buttons":["add","pick","none"],"columns":["id","title"],"headers":["ID","ชื่อเรื่อง"]}, h)
print(last.message)
print(last.state)
"#;
#[test]
fn rejects_bad_token_host_method_path_and_size() {
    let w = Window::start(APP);
    let host = w.host();
    // Token is required on every route, before routing.
    assert_eq!(w.send("GET", "/", &host, "", "").status, 403);
    assert_eq!(w.send("GET", "/?t=00", &host, "", "").status, 403);
    let wrong = "0".repeat(32);
    assert_eq!(
        w.send("GET", &format!("/?t={wrong}"), &host, "", "").status,
        403
    );
    assert_eq!(
        w.send("GET", "/nope", &host, "", "").status,
        403,
        "unknown path without token"
    );
    assert_eq!(
        w.send(
            "POST",
            "/event",
            &host,
            &format!("X-Tai-Token: {wrong}\r\n"),
            "{}"
        )
        .status,
        403
    );
    // Host must be exactly 127.0.0.1:PORT (DNS rebinding).
    let t = format!("/?t={}", w.token);
    for bad in [
        format!("localhost:{}", w.port),
        "evil.example".into(),
        format!("127.0.0.1:{}", w.port + 1),
    ] {
        assert_eq!(w.send("GET", &t, &bad, "", "").status, 403, "{bad}");
    }
    // Cross-origin requests are refused.
    let r = w.send(
        "POST",
        "/event",
        &host,
        &format!(
            "X-Tai-Token: {}\r\nOrigin: http://evil.example\r\n",
            w.token
        ),
        r#"{"action":"open"}"#,
    );
    assert_eq!(r.status, 403);
    // A wrong header token wins over a correct query token.
    let r = w.send(
        "GET",
        &format!("/?t={}", w.token),
        &host,
        &format!("X-Tai-Token: {wrong}\r\n"),
        "",
    );
    assert_eq!(r.status, 403);
    // The favicon needs no token and serves nothing.
    let r = w.send("GET", "/favicon.ico", &host, "", "");
    assert_eq!(r.status, 204, "{}", r.head);
    assert!(r.body.is_empty());
    assert_eq!(w.get("/nope").status, 404);
    let r = w.get("/event");
    assert_eq!(r.status, 405);
    assert!(r.head.contains("Allow: GET, POST"), "{}", r.head);
    let r = w.send("HEAD", &format!("/?t={}", w.token), &host, "", "");
    assert_eq!(r.status, 405);
    assert!(r.head.contains("Allow: GET, POST"), "{}", r.head);
    assert!(r.body.is_empty(), "HEAD reply has a body");
    let r = w.send("OPTIONS", &format!("/event?t={}", w.token), &host, "", "");
    assert_eq!(r.status, 405);
    assert_eq!(
        w.send("GET", "/launch/whatever", &host, "", "").status,
        403,
        "no launch code without an opener"
    );
    assert_eq!(w.post("/", "").status, 405);
    let big = format!(r#"{{"action":"add","text":"{}"}}"#, "x".repeat(70 * 1024));
    assert_eq!(w.post("/event", &big).status, 413);
    assert_eq!(w.post("/event", "not json").status, 400);
    assert_eq!(w.post("/event", r#"{"action":"nope"}"#).status, 400);
    assert_eq!(
        w.post("/event", r#"{"action":"pick","row":5}"#).status,
        400,
        "row past the table"
    );
    // The page and its assets, with a strict CSP and no external resources.
    let page = w.get("/");
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(
        page.head.contains("text/html; charset=utf-8"),
        "{}",
        page.head
    );
    assert!(
        page.head.contains(
            "Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'"
        ),
        "{}",
        page.head
    );
    assert!(page.head.contains("Referrer-Policy: no-referrer"));
    assert!(page.head.contains("Cache-Control: no-store"));
    assert!(page.body.contains("/app.js?t="), "{}", page.body);
    assert!(!page.body.contains("http"), "no external resources");
    let js = w.get("/app.js");
    assert_eq!(js.status, 200);
    assert!(js.head.contains("text/javascript"), "{}", js.head);
    assert!(js.body.contains("/event"));
    let css = w.get("/app.css");
    assert_eq!(css.status, 200);
    assert!(css.head.contains("text/css"), "{}", css.head);
    // Still serving normally after all the rejections.
    let view = w.event(r#"{"action":"open"}"#);
    assert_eq!(view["message"], "สวัสดี");
    let (ok, out) = w.close();
    assert!(ok);
    assert_eq!(out, "สวัสดี\n1\n");
}
#[test]
fn events_follow_appkit_semantics() {
    let w = Window::start(APP);
    // `open` returns the whole view: config plus the startup handler result.
    let view = w.event(r#"{"action":"open"}"#);
    assert_eq!(view["title"], "ทดสอบ");
    assert_eq!(view["label"], "ชื่อ");
    assert_eq!(view["placeholder"], "พิมพ์");
    assert_eq!(view["buttons"], serde_json::json!(["add", "pick", "none"]));
    assert_eq!(view["headers"], serde_json::json!(["ID", "ชื่อเรื่อง"]));
    assert_eq!(view["message"], "สวัสดี");
    assert_eq!(view["text"], "seed");
    assert_eq!(view["rows"], serde_json::json!([]));
    // Reloading the page does not run the handler again.
    let again = w.event(r#"{"action":"open"}"#);
    assert_eq!(again["message"], "สวัสดี");
    // A click updates message and rows; Thai text survives the round trip.
    let view = w.event(r#"{"action":"add","text":"ไทย ☕","row":-1}"#);
    assert_eq!(view["message"], "added");
    assert_eq!(
        view["rows"],
        serde_json::json!([["7", "ไทย ☕"], ["8", "b"]])
    );
    assert!(view.get("text").is_none(), "{view}");
    // Selection reaches the handler as the original row Dict.
    let view = w.event(r#"{"action":"pick","text":"","row":0}"#);
    assert_eq!(view["message"], "picked 7 ไทย ☕");
    assert!(view.get("rows").is_none(), "{view}");
    // No selection: empty Dict.
    let view = w.event(r#"{"action":"none","text":""}"#);
    assert_eq!(view["message"], "none");
    let (ok, out) = w.close();
    assert!(ok);
    assert_eq!(out, "none\n3\n");
}
#[test]
fn handler_error_ends_the_program_with_failure() {
    let w = Window::start(
        r#"
fn h(event: Dict) -> Dict {
    if event.action == "open" { return {} }
    return {"rows":[{"x":1}]}
}
window({"buttons":["go"]}, h)
"#,
    );
    let r = w.post("/event", r#"{"action":"go"}"#);
    assert_eq!(r.status, 500);
    let mut w = w;
    let deadline = Instant::now() + LIMIT;
    let status = loop {
        if let Some(s) = w.child.try_wait().unwrap() {
            break s;
        }
        assert!(Instant::now() < deadline, "did not exit");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(!status.success());
}
// Native builds embed ui.rs (and its page assets) into the generated program.
#[cfg(target_os = "macos")]
#[test]
fn native_build_serves_the_same_page() {
    let w = Window::launch(APP, true, None);
    assert_eq!(w.get("/").status, 200);
    assert!(w.get("/app.js").body.contains("/event"));
    let view = w.event(r#"{"action":"open"}"#);
    assert_eq!(view["title"], "ทดสอบ");
    let view = w.event(r#"{"action":"add","text":"ก","row":-1}"#);
    assert_eq!(view["rows"], serde_json::json!([["7", "ก"], ["8", "b"]]));
    let (ok, out) = w.close();
    assert!(ok);
    assert_eq!(out, "added\n2\n");
}
const SIMPLE: &str = r#"
fn h(event: Dict) -> Dict { return {"message":"m " + event.action} }
print(window({"buttons":["go"]}, h).message)
"#;
// A tab-close beacon ends the window only if the page does not come back within 3 s.
#[test]
fn tab_close_beacon_waits_for_a_reload() {
    let mut w = Window::start(SIMPLE);
    let beacon = format!("/close?t={}&grace=1", w.token);
    let host = w.host();
    let r = w.send(
        "POST",
        &beacon,
        &host,
        "Origin: http://evil.example\r\n",
        "",
    );
    assert_eq!(r.status, 403, "foreign Origin refused");
    let r = w.send("POST", &beacon, &host, "", "");
    assert_eq!(r.status, 200, "{}", r.body);
    // Reload within the grace period: the window stays.
    assert_eq!(w.get("/").status, 200);
    assert!(
        w.exited(Duration::from_millis(4000)).is_none(),
        "exited after a reload"
    );
    assert_eq!(w.event(r#"{"action":"go"}"#)["message"], "m go");
    // No reload: the window ends with the last result.
    let r = w.send("POST", &beacon, &host, "", "");
    assert_eq!(r.status, 200);
    let status = w
        .exited(LIMIT)
        .expect("window kept running after the tab closed");
    assert!(status.success());
    let mut out = String::new();
    w.child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    assert_eq!(out, "m go\n");
}
#[cfg(unix)]
fn location(r: &Reply) -> &str {
    r.head
        .lines()
        .find_map(|l| l.strip_prefix("Location: "))
        .unwrap_or("")
}
// The opener gets a one-time launch URL, never the session token.
#[cfg(unix)]
#[test]
fn launch_code_is_single_use_and_separate_from_the_token() {
    let w = Window::launch(SIMPLE, false, Some(60_000));
    let url = w.opened_url();
    let prefix = format!("http://127.0.0.1:{}/launch/", w.port);
    let code = url.strip_prefix(&prefix).expect(&url).to_owned();
    assert_eq!(code.len(), 32);
    assert!(!url.contains(&w.token), "token leaked to the opener");
    let host = w.host();
    let path = format!("/launch/{code}");
    assert_eq!(
        w.send("GET", &path, &format!("localhost:{}", w.port), "", "")
            .status,
        403
    );
    assert_eq!(w.send("GET", "/launch/0", &host, "", "").status, 403);
    assert_eq!(w.send("POST", &path, &host, "", "").status, 403);
    let r = w.send("GET", &path, &host, "", "");
    assert_eq!(r.status, 303, "{}", r.head);
    assert_eq!(location(&r), format!("/?t={}", w.token));
    assert_eq!(
        w.send("GET", &path, &host, "", "").status,
        403,
        "reused code"
    );
    let (ok, out) = w.close();
    assert!(ok);
    assert_eq!(out, "m open\n");
}
#[cfg(unix)]
#[test]
fn launch_code_expires() {
    let w = Window::launch(SIMPLE, false, Some(200));
    let url = w.opened_url();
    std::thread::sleep(Duration::from_millis(400));
    let path = url.split_once(&w.host()).unwrap().1.to_owned();
    assert_eq!(w.send("GET", &path, &w.host(), "", "").status, 403);
    let (ok, _) = w.close();
    assert!(ok);
}
