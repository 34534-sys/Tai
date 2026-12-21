// Window support. `common` holds the platform-neutral logic (config validation, row
// rendering, scripted events); `headless` runs scripted `window_test` anywhere; `mac`
// drives AppKit; `browser` serves the window as a local web page. Everything lives in this
// one file because native builds embed it whole (compiler.rs inlines the `include_str!`
// page assets from src/ui/ when it does).
use super::{R, Value};
pub fn run(
    config: Value,
    events: Option<Value>,
    handler: impl FnMut(Value) -> R<Value>,
) -> R<Value> {
    #[cfg(target_os = "macos")]
    {
        // TAI_WINDOW=headless forces the portable backend for scripted runs and
        // TAI_WINDOW=browser the web page for interactive ones (both used by tests).
        let mode = std::env::var("TAI_WINDOW").unwrap_or_default();
        if events.is_some() && mode == "headless" {
            return headless::run(config, events, handler);
        }
        if events.is_none() && mode == "browser" {
            return browser::run(config, handler);
        }
        mac::run(config, events, handler)
    }
    #[cfg(not(target_os = "macos"))]
    {
        if events.is_none() {
            return browser::run(config, handler);
        }
        headless::run(config, events, handler)
    }
}
mod common {
    use super::super::{Fields, R, Rc, Value};
    use Value::{Array, Int, Object, String as Text};
    pub fn text(v: impl Into<String>) -> Value {
        Text(Rc::new(v.into()))
    }
    pub fn dict(d: Fields) -> Value {
        Object(Rc::new(("Dict".into(), d)))
    }
    pub fn array(v: Vec<Value>) -> Value {
        Array(Rc::new(v.into()))
    }
    pub fn fields(v: &Value) -> R<&Fields> {
        if let Object(d) = v
            && d.0 == "Dict"
        {
            Ok(&d.1)
        } else {
            Err("window expects a Dict".into())
        }
    }
    pub fn string<'a>(d: &'a Fields, k: &str, default: &'a str) -> R<&'a str> {
        match d.get(k) {
            None => Ok(default),
            Some(Text(s)) => Ok(s),
            _ => Err(format!("expected String for {k}")),
        }
    }
    fn labels(d: &Fields, k: &str, default: Vec<Value>, max: usize) -> R<Vec<Value>> {
        let Some(v) = d.get(k) else {
            return Ok(default);
        };
        let Array(a) = v else {
            return Err(format!("expected Array for {k}"));
        };
        if a.len() > max {
            return Err(format!("at most {max} {k}"));
        }
        let mut items = vec![];
        for x in a.iter() {
            if !matches!(&x,Text(s) if !s.trim().is_empty()) || items.contains(&x) {
                return Err(format!("expected unique nonempty strings for {k}"));
            }
            items.push(x)
        }
        Ok(items)
    }
    /// Validated window configuration.
    pub struct Config {
        pub title: String,
        pub label: String,
        pub placeholder: String,
        pub buttons: Vec<Value>,
        pub headers: Vec<Value>,
        pub columns: Vec<Value>,
    }
    pub fn config(d: &Fields) -> R<Config> {
        let title = string(d, "title", "Tai")?;
        let buttons = labels(d, "buttons", vec![text("OK")], 4)?;
        if buttons.is_empty() || buttons.contains(&text("open")) {
            return Err("provide at least one button and reserve open for startup".into());
        }
        let columns = labels(d, "columns", vec![], 6)?;
        let headers = labels(d, "headers", columns.clone(), 6)?;
        if headers.len() != columns.len() {
            return Err("headers and columns must have equal lengths".into());
        }
        Ok(Config {
            title: title.into(),
            label: string(d, "label", title)?.into(),
            placeholder: string(d, "placeholder", "")?.into(),
            buttons,
            headers,
            columns,
        })
    }
    /// What the handler's result asks the window to show.
    pub struct Update {
        pub message: String,
        /// Replaces the input field text when present.
        pub text: Option<String>,
        /// Replaces the table (rendered cells) and clears the selection when present.
        pub rows: Option<Vec<Vec<String>>>,
    }
    /// Validates a handler result. When it carries `rows`, the raw rows are stored in
    /// `raw` so a later selection can hand the original Dict back to the handler.
    pub fn build_update(d: &Fields, columns: &[Value], raw: &mut Value) -> R<Update> {
        let message = string(d, "message", "")?.to_owned();
        let text = if d.contains_key("text") {
            Some(string(d, "text", "")?.to_owned())
        } else {
            None
        };
        let mut rows = None;
        if let Some(v) = d.get("rows") {
            let Array(a) = v else {
                return Err("rows must be an Array of Dict".into());
            };
            if a.len() > 10000 || (a.len() != 0 && columns.is_empty()) {
                return Err("window needs columns and supports at most 10000 rows".into());
            }
            let mut visible = Vec::with_capacity(a.len());
            for item in a.iter() {
                let row = fields(&item)?;
                let mut cells = Vec::with_capacity(columns.len());
                for col in columns {
                    let Text(key) = col else { unreachable!() };
                    let x = row
                        .get(key.as_str())
                        .ok_or_else(|| format!("missing column {key}"))?;
                    cells.push(match x {
                        Text(s) => s.as_str().to_owned(),
                        Value::Missing | Value::Unit => String::new(),
                        Int(_) | Value::Bool(_) | Value::F32(_) | Value::F64(_) => x.show(),
                        _ => return Err(format!("expected scalar column {key}")),
                    });
                }
                visible.push(cells)
            }
            *raw = v.clone();
            rows = Some(visible);
        }
        Ok(Update {
            message,
            text,
            rows,
        })
    }
    /// One scripted event. `button` is an index into the buttons (-1 closes the window),
    /// `row` is -1 for "leave the selection alone".
    pub struct Step {
        pub button: i64,
        pub row: i64,
        pub text: Option<String>,
    }
    pub fn script(event: Option<Value>, buttons: &[Value]) -> R<Step> {
        let Some(event) = event else {
            return Ok(Step {
                button: -1,
                row: -1,
                text: None,
            });
        };
        let d = fields(&event)?;
        let btn = d.get("action").ok_or("expected test action")?;
        let button = buttons
            .iter()
            .position(|x| x == btn)
            .ok_or("unknown test button")? as i64;
        let text = if d.contains_key("text") {
            Some(string(d, "text", "")?.to_owned())
        } else {
            None
        };
        let row = d.get("row").map(Value::int).transpose()?.unwrap_or(-1);
        if row < -1 {
            return Err("invalid test row".into());
        }
        Ok(Step { button, row, text })
    }
}
mod headless {
    // Scripted-window semantics, mirroring `tai_ui_next` in ui.m with a script (test mode):
    //  * Each loop the handler runs first; its result updates the view (message, `text`
    //    replaces the input field, `rows` replaces the table and clears the selection).
    //  * Then the next script event is consumed. `action` picks a button by index in
    //    `buttons` (unknown label: error "unknown test button"; missing: "expected test
    //    action"). The next handler call sees `action` = that label.
    //  * `text` in the event replaces the input field. When omitted, the handler sees the
    //    current field text: the last event `text`, or the last handler-result `text`,
    //    whichever came later (initially "").
    //  * `row` >= 0 selects that row of the table as last set by a handler (rows persist
    //    across steps when a handler omits `rows`); the handler's `selected` is that
    //    row's original Dict. A row at or past the row count (so any row when no rows were
    //    set) is an error: "invalid window action or selection". When `row` is omitted the
    //    existing selection stays, so `selected` stays the previous row until a handler
    //    returns new `rows`; with no selection `selected` is an empty Dict. A row < -1 is
    //    "invalid test row".
    //  * An empty step (the script ran out of events) closes the window: `run` returns
    //    the last handler result. `window_test(cfg, [], h)` calls the handler once, with
    //    action "open", and returns its result.
    use super::super::{Fields, R, Value};
    use super::common::{array, build_update, config, dict, fields, script, text};
    use Value::Array;
    pub fn run(
        config_value: Value,
        events: Option<Value>,
        mut handler: impl FnMut(Value) -> R<Value>,
    ) -> R<Value> {
        let cfg = config(fields(&config_value)?)?;
        let Some(Array(events)) = events else {
            return Err("window_test expects Array events".into());
        };
        let mut raw = array(vec![]);
        let mut visible_rows = 0usize;
        let mut selected_row: Option<usize> = None;
        let mut state = dict(Fields::new());
        let mut action = text("open");
        let mut input = String::new();
        let mut selected = dict(Fields::new());
        let mut index = 0;
        loop {
            let result = handler(dict(Fields::from([
                ("action".into(), action),
                ("text".into(), text(input.clone())),
                ("selected".into(), selected),
                ("state".into(), state.clone()),
            ])))?;
            let view = fields(&result)?;
            if let Some(s) = view.get("state") {
                state = s.clone()
            }
            let update = build_update(view, &cfg.columns, &mut raw)?;
            if let Some(t) = update.text {
                input = t;
            }
            if let Some(rows) = update.rows {
                visible_rows = rows.len();
                selected_row = None;
            }
            let step = script(events.get(index), &cfg.buttons)?;
            index += 1;
            if step.row >= visible_rows as i64 {
                return Err("invalid window action or selection".into());
            }
            if let Some(t) = step.text {
                input = t;
            }
            if step.row >= 0 {
                selected_row = Some(step.row as usize);
            }
            if step.button < 0 {
                return Ok(result);
            }
            action = cfg.buttons[step.button as usize].clone();
            let Value::Array(items) = &raw else {
                unreachable!()
            };
            selected = selected_row
                .and_then(|r| items.get(r))
                .unwrap_or_else(|| dict(Fields::new()));
        }
    }
}
#[cfg(target_os = "macos")]
mod mac {
    use super::super::{Fields, R, Value, data};
    use super::common::{array, build_update, config, dict, fields, script, text};
    use Value::{Array, Int, String as Text};
    use std::ffi::{CString, c_char};
    unsafe extern "C" {
        fn tai_ui_open(config: *const c_char, test: i32) -> i32;
        fn tai_ui_update(values: *const c_char) -> i32;
        fn tai_ui_next(
            event: *const c_char,
            text: *mut *const u8,
            len: *mut usize,
            selected: *mut i64,
        ) -> i32;
        fn tai_ui_close();
    }
    struct Window;
    impl Drop for Window {
        fn drop(&mut self) {
            // SAFETY: created once after acquiring the main thread's single window.
            unsafe { tai_ui_close() }
        }
    }
    fn json(d: Fields) -> R<CString> {
        let Text(s) = data::call("json_encode", &[dict(d)], &[])? else {
            unreachable!()
        };
        CString::new(s.as_str()).map_err(|_| "invalid UI data".into())
    }
    fn push(update: super::common::Update) -> R<()> {
        let mut view = Fields::from([("message".into(), text(update.message))]);
        if let Some(t) = update.text {
            view.insert("text".into(), text(t));
        }
        if let Some(rows) = update.rows {
            let rows = rows
                .into_iter()
                .map(|r| array(r.into_iter().map(text).collect()))
                .collect();
            view.insert("rows".into(), array(rows));
        }
        let payload = json(view)?;
        // SAFETY: AppKit consumes the serialized view synchronously and retains no input pointer.
        if unsafe { tai_ui_update(payload.as_ptr()) } != 0 {
            return Err("cannot update AppKit window".into());
        }
        Ok(())
    }
    pub fn run(
        config_value: Value,
        events: Option<Value>,
        mut handler: impl FnMut(Value) -> R<Value>,
    ) -> R<Value> {
        let cfg = config(fields(&config_value)?)?;
        let settings = json(Fields::from([
            ("title".into(), text(cfg.title.clone())),
            ("label".into(), text(cfg.label.clone())),
            ("placeholder".into(), text(cfg.placeholder.clone())),
            ("buttons".into(), array(cfg.buttons.clone())),
            ("headers".into(), array(cfg.headers.clone())),
        ]))?;
        let (buttons, columns) = (cfg.buttons, cfg.columns);
        let script_events = match events {
            Some(Array(a)) => Some(a),
            None => None,
            _ => return Err("window_test expects Array events".into()),
        };
        // SAFETY: open rejects nested and off-main invocations without touching an existing window.
        let opened = unsafe { tai_ui_open(settings.as_ptr(), script_events.is_some() as i32) };
        if opened == -2 {
            return Err("window requires the main thread with no other open window".into());
        }
        let _window = Window;
        if opened == -3 {
            return Err("button labels are too wide".into());
        }
        if opened != 0 {
            return Err("could not start AppKit".into());
        }
        let mut rows = array(vec![]);
        let mut state = dict(Fields::new());
        let mut action = text("open");
        let mut input = text("");
        let mut selected = dict(Fields::new());
        let mut index = 0;
        loop {
            let result = handler(dict(Fields::from([
                ("action".into(), action),
                ("text".into(), input),
                ("selected".into(), selected),
                ("state".into(), state.clone()),
            ])))?;
            let view = fields(&result)?;
            if let Some(s) = view.get("state") {
                state = s.clone()
            }
            push(build_update(view, &columns, &mut rows)?)?;
            let step = script_events
                .as_ref()
                .map(|a| {
                    script(a.get(index), &buttons).and_then(|s| {
                        let mut e = Fields::new();
                        if let Some(t) = s.text {
                            e.insert("text".into(), text(t));
                        }
                        e.insert("row".into(), Int(s.row));
                        e.insert("button".into(), Int(s.button));
                        json(e)
                    })
                })
                .transpose()?;
            index += 1;
            let mut bytes = std::ptr::null();
            let mut len = 0;
            let mut row = -1;
            // SAFETY: live window, valid output pointers. Input bytes are owned by the
            // bridge until the next action or close. Copy them before invoking Tai.
            let clicked = unsafe {
                tai_ui_next(
                    step.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                    &mut bytes,
                    &mut len,
                    &mut row,
                )
            };
            if clicked == 0 {
                return Ok(result);
            }
            if clicked < 0 || clicked as usize > buttons.len() {
                return Err("invalid window action or selection".into());
            }
            action = buttons[clicked as usize - 1].clone();
            input = if len == 0 {
                text("")
            } else {
                if bytes.is_null() {
                    return Err("missing AppKit input".into());
                }
                let data = unsafe { std::slice::from_raw_parts(bytes, len) };
                text(std::str::from_utf8(data).map_err(|_| "invalid AppKit UTF-8")?)
            };
            let Array(items) = &rows else { unreachable!() };
            selected = items
                .get(row as usize)
                .unwrap_or_else(|| dict(Fields::new()));
        }
    }
}
mod browser {
    // The window as a page on http://127.0.0.1:PORT, for systems without AppKit.
    // Event semantics match `mac`: the handler runs once with action "open" before the page
    // is served, then once per button click with the page's input text, the clicked row's
    // original Dict (or an empty Dict) as `selected`, and the last returned `state`.
    // POST /event with action "open" re-sends the whole view (page load or reload) without
    // calling the handler; POST /close ends `run` with the last handler result.
    //
    // Security: listens on 127.0.0.1 only; every request needs the 128-bit random token
    // (`t` query parameter or X-Tai-Token header, compared in constant time) and the exact
    // Host `127.0.0.1:PORT` (defeats DNS rebinding); a foreign Origin is refused (CSRF);
    // bodies are capped at 64 KiB; responses carry a strict CSP, no-store and no-referrer.
    use super::super::{Fields, R, Value, data, web};
    use super::common::{Config, array, build_update, config, dict, fields, string, text};
    use Value::{Array, Int, String as Text};
    use std::{
        io::Read,
        net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
        path::PathBuf,
        time::Duration,
    };
    const PAGE: &str = include_str!("ui/page.html");
    const SCRIPT: &str = include_str!("ui/app.js");
    const STYLE: &str = include_str!("ui/app.css");
    const LIMIT: usize = 64 * 1024;
    const HEADERS: &str = "Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n";
    const ROUTES: [(&str, &str); 5] = [
        ("/", "GET"),
        ("/app.js", "GET"),
        ("/app.css", "GET"),
        ("/event", "POST"),
        ("/close", "POST"),
    ];

    /// 16 random bytes from the OS, hex encoded.
    #[cfg(unix)]
    fn token() -> R<String> {
        let mut bytes = [0u8; 16];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .map_err(|e| format!("window: cannot read random token: {e}"))?;
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }
    /// Windows: std's `RandomState` keys (two u64) come from the OS CSPRNG (ProcessPrng, the
    /// same generator behind BCryptGenRandom), so SipHash output under those keys is
    /// unpredictable to other local users. Chosen over a BCryptGenRandom declaration because
    /// it needs no `unsafe`, and over sha2 because native builds embed this file with no
    /// crates. pid and time only make the two hashed inputs distinct.
    #[cfg(not(unix))]
    fn token() -> R<String> {
        use std::hash::{BuildHasher, RandomState};
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seed = (std::process::id(), nanos);
        let a = RandomState::new().hash_one((seed, 0u8));
        let b = RandomState::new().hash_one((seed, 1u8));
        Ok(format!("{a:016x}{b:016x}"))
    }
    fn same(a: &str, b: &str) -> bool {
        a.len() == b.len()
            && a.bytes()
                .zip(b.bytes())
                .fold(0, |acc, (x, y)| acc | (x ^ y))
                == 0
    }
    /// The opener sees only a private redirect file, so the token never appears in another
    /// process's command line (readable by other local users). Removed on first page load
    /// and when the window closes.
    struct Launch(Option<PathBuf>);
    impl Drop for Launch {
        fn drop(&mut self) {
            if let Some(p) = self.0.take() {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    fn launch(url: &str, port: u16) -> Launch {
        if std::env::var("TAI_NO_BROWSER").is_ok_and(|v| v == "1") {
            return Launch(None);
        }
        let path =
            std::env::temp_dir().join(format!("tai-window-{}-{port}.html", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let page = format!(
            "<!DOCTYPE html><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"0;url={url}\"><a href=\"{url}\">Open Tai window</a>\n"
        );
        let written = options
            .open(&path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, page.as_bytes()));
        if written.is_err() {
            return Launch(None);
        }
        let mut command = if cfg!(target_os = "macos") {
            std::process::Command::new("open")
        } else if cfg!(windows) {
            let mut c = std::process::Command::new("cmd");
            c.args(["/C", "start", ""]);
            c
        } else {
            std::process::Command::new("xdg-open")
        };
        let child = command
            .arg(&path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        // Failing to open a browser is not an error: the URL is on stderr.
        if let Ok(mut child) = child {
            std::thread::spawn(move || child.wait());
        }
        Launch(Some(path))
    }
    struct Window {
        cfg: Config,
        raw: Value,
        rows: Vec<Vec<String>>,
        message: String,
        input: String,
        state: Value,
        last: Value,
    }
    impl Window {
        /// Runs the handler and applies its result; returns the view delta for the page.
        fn call(
            &mut self,
            handler: &mut impl FnMut(Value) -> R<Value>,
            action: Value,
            selected: Value,
        ) -> R<Fields> {
            let result = handler(dict(Fields::from([
                ("action".into(), action),
                ("text".into(), text(self.input.clone())),
                ("selected".into(), selected),
                ("state".into(), self.state.clone()),
            ])))?;
            let view = fields(&result)?;
            if let Some(s) = view.get("state") {
                self.state = s.clone()
            }
            let update = build_update(view, &self.cfg.columns, &mut self.raw)?;
            self.message = update.message.clone();
            let mut delta = Fields::from([("message".into(), text(update.message))]);
            if let Some(t) = update.text {
                self.input = t.clone();
                delta.insert("text".into(), text(t));
            }
            if let Some(rows) = update.rows {
                delta.insert("rows".into(), cells(&rows));
                self.rows = rows;
            }
            self.last = result;
            Ok(delta)
        }
        fn full(&self) -> Fields {
            Fields::from([
                ("title".into(), text(self.cfg.title.clone())),
                ("label".into(), text(self.cfg.label.clone())),
                ("placeholder".into(), text(self.cfg.placeholder.clone())),
                ("buttons".into(), array(self.cfg.buttons.clone())),
                ("headers".into(), array(self.cfg.headers.clone())),
                ("message".into(), text(self.message.clone())),
                ("text".into(), text(self.input.clone())),
                ("rows".into(), cells(&self.rows)),
            ])
        }
    }
    fn cells(rows: &[Vec<String>]) -> Value {
        array(
            rows.iter()
                .map(|r| array(r.iter().cloned().map(text).collect()))
                .collect(),
        )
    }
    fn json(d: Fields) -> String {
        match data::call("json_encode", &[dict(d)], &[]) {
            Ok(Text(s)) => s.as_str().to_owned(),
            _ => "{}".into(),
        }
    }
    fn send(s: &mut TcpStream, code: u16, mime: &str, extra: &str, body: &str) {
        let extra = format!("Content-Length: {}\r\n{HEADERS}{extra}", body.len());
        let _ = web::write_response(s, code, mime, &extra, body.as_bytes());
    }
    /// Error replies can come before the request body was read; drain a little so closing
    /// the socket does not reset the connection before the client reads the status.
    fn fail(s: &mut TcpStream, code: u16) {
        let extra = if code == 405 {
            "Allow: GET, POST\r\n"
        } else {
            ""
        };
        send(
            s,
            code,
            "application/json",
            extra,
            &format!("{{\"error\":{code}}}"),
        );
        let _ = s.shutdown(Shutdown::Write);
        let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = std::io::copy(&mut s.take(1 << 20), &mut std::io::sink());
    }
    enum Flow {
        Next,
        Close,
        Fail(String),
    }
    fn get<'a>(d: &'a Fields, k: &str) -> &'a str {
        match d.get(k) {
            Some(Text(s)) => s.as_str(),
            _ => "",
        }
    }
    fn handle(
        s: &mut TcpStream,
        port: u16,
        token: &str,
        w: &mut Window,
        launch: &mut Launch,
        handler: &mut impl FnMut(Value) -> R<Value>,
    ) -> Flow {
        let req = match web::request(s, port, LIMIT, 403) {
            Ok(r) => r,
            Err(code) => {
                fail(s, code);
                return Flow::Next;
            }
        };
        let Ok(req) = fields(&req) else {
            fail(s, 500);
            return Flow::Next;
        };
        let headers = match req.get("headers").map(fields) {
            Some(Ok(h)) => h,
            _ => {
                fail(s, 500);
                return Flow::Next;
            }
        };
        let query = get(req, "query")
            .split('&')
            .find_map(|p| p.strip_prefix("t="))
            .unwrap_or("");
        let given = match headers.get("x-tai-token") {
            Some(Text(t)) => t.as_str(),
            _ => query,
        };
        if get(headers, "host") != format!("127.0.0.1:{port}") || !same(given, token) {
            fail(s, 403);
            return Flow::Next;
        }
        let (method, path) = (get(req, "method"), get(req, "path"));
        if !ROUTES.contains(&(path, method)) {
            fail(
                s,
                if ROUTES.iter().any(|r| r.0 == path) {
                    405
                } else {
                    404
                },
            );
            return Flow::Next;
        }
        match path {
            "/" => {
                launch.0.take().map(std::fs::remove_file);
                send(s, 200, "text/html", "", &PAGE.replace("{{TOKEN}}", token))
            }
            "/app.js" => send(s, 200, "text/javascript", "", SCRIPT),
            "/app.css" => send(s, 200, "text/css", "", STYLE),
            "/close" => {
                send(s, 200, "application/json", "", "{\"closed\":true}");
                return Flow::Close;
            }
            _ => match event(get(req, "body"), w) {
                Err(code) => fail(s, code),
                Ok(None) => send(s, 200, "application/json", "", &json(w.full())),
                Ok(Some((action, selected))) => match w.call(handler, action, selected) {
                    Ok(delta) => send(s, 200, "application/json", "", &json(delta)),
                    Err(e) => {
                        let body = json(Fields::from([("error".into(), text(e.clone()))]));
                        send(s, 500, "application/json", "", &body);
                        return Flow::Fail(e);
                    }
                },
            },
        }
        Flow::Next
    }
    /// Validates a POST /event body. `None` means "open": re-send the whole view.
    /// Otherwise records the input text and returns the action and selected row.
    fn event(body: &str, w: &mut Window) -> Result<Option<(Value, Value)>, u16> {
        let v = data::call("json_decode", &[text(body)], &[]).map_err(|_| 400u16)?;
        let d = fields(&v).map_err(|_| 400u16)?;
        let action = d.get("action").ok_or(400u16)?;
        if *action == text("open") {
            return Ok(None);
        }
        if !w.cfg.buttons.contains(action) {
            return Err(400);
        }
        let input = string(d, "text", &w.input).map_err(|_| 400u16)?.to_owned();
        let row = match d.get("row") {
            None => -1,
            Some(Int(r)) if (-1..w.rows.len() as i64).contains(r) => *r,
            _ => return Err(400),
        };
        w.input = input;
        let Array(items) = &w.raw else {
            return Err(500);
        };
        let selected = usize::try_from(row)
            .ok()
            .and_then(|r| items.get(r))
            .unwrap_or_else(|| dict(Fields::new()));
        Ok(Some((action.clone(), selected)))
    }
    pub fn run(config_value: Value, mut handler: impl FnMut(Value) -> R<Value>) -> R<Value> {
        let cfg = config(fields(&config_value)?)?;
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| format!("window: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let token = token()?;
        let mut w = Window {
            cfg,
            raw: array(vec![]),
            rows: vec![],
            message: String::new(),
            input: String::new(),
            state: dict(Fields::new()),
            last: dict(Fields::new()),
        };
        // AppKit calls the handler with "open" as the window appears; do it before serving
        // so the first page load already shows its result.
        w.call(&mut handler, text("open"), dict(Fields::new()))?;
        let url = format!("http://127.0.0.1:{port}/?t={token}");
        eprintln!("Tai window {url}");
        let mut launch = launch(&url, port);
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
            match handle(&mut s, port, &token, &mut w, &mut launch, &mut handler) {
                Flow::Next => {}
                Flow::Close => return Ok(w.last),
                Flow::Fail(e) => return Err(e),
            }
        }
        Err("window: server stopped".into())
    }
}
