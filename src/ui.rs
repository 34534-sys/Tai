// Window support. `common` holds the platform-neutral logic (config validation, row
// rendering, scripted events); `headless` runs scripted `window_test` anywhere; `mac`
// drives AppKit. Everything lives in this one file because native builds embed it whole.
use super::{R, Value};
pub fn run(
    config: Value,
    events: Option<Value>,
    handler: impl FnMut(Value) -> R<Value>,
) -> R<Value> {
    #[cfg(target_os = "macos")]
    {
        // TAI_WINDOW=headless forces the portable backend for scripted runs (used by tests).
        let headless = std::env::var("TAI_WINDOW").is_ok_and(|v| v == "headless");
        if events.is_some() && headless {
            return headless::run(config, events, handler);
        }
        mac::run(config, events, handler)
    }
    #[cfg(not(target_os = "macos"))]
    {
        if events.is_none() {
            return Err("window requires macOS".into());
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
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))] // only AppKit renders these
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
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))] // only AppKit renders these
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
