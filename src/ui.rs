#[cfg(not(target_os = "macos"))]
use super::{R, Value};
#[cfg(not(target_os = "macos"))]
pub fn run(_: Value, _: Option<Value>, _: impl FnMut(Value) -> R<Value>) -> R<Value> {
    Err("window requires macOS".into())
}
#[cfg(target_os = "macos")]
pub use mac::run;
#[cfg(target_os = "macos")]
mod mac {
    use super::super::{Fields, R, Rc, Value, data};
    use Value::{Array, Int, Object, String as Text};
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
    fn text(v: impl Into<String>) -> Value {
        Text(Rc::new(v.into()))
    }
    fn dict(d: Fields) -> Value {
        Object(Rc::new(("Dict".into(), d)))
    }
    fn array(v: Vec<Value>) -> Value {
        Array(Rc::new(v.into()))
    }
    fn fields(v: &Value) -> R<&Fields> {
        if let Object(d) = v
            && d.0 == "Dict"
        {
            Ok(&d.1)
        } else {
            Err("window expects a Dict".into())
        }
    }
    fn json(d: Fields) -> R<CString> {
        let Text(s) = data::call("json_encode", &[dict(d)], &[])? else {
            unreachable!()
        };
        CString::new(s.as_str()).map_err(|_| "invalid UI data".into())
    }
    fn string<'a>(d: &'a Fields, k: &str, default: &'a str) -> R<&'a str> {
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
    fn config(d: &Fields) -> R<(CString, Vec<Value>, Vec<Value>)> {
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
        let payload = json(Fields::from([
            ("title".into(), text(title)),
            ("label".into(), text(string(d, "label", title)?)),
            ("placeholder".into(), text(string(d, "placeholder", "")?)),
            ("buttons".into(), array(buttons.clone())),
            ("headers".into(), array(headers)),
        ]))?;
        Ok((payload, buttons, columns))
    }
    fn apply(d: &Fields, columns: &[Value], rows: &mut Value) -> R<()> {
        let mut update = Fields::from([("message".into(), text(string(d, "message", "")?))]);
        if d.contains_key("text") {
            update.insert("text".into(), text(string(d, "text", "")?));
        }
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
                        Text(_) => x.clone(),
                        Value::Missing | Value::Unit => text(""),
                        Int(_) | Value::Bool(_) | Value::F32(_) | Value::F64(_) => text(x.show()),
                        _ => return Err(format!("expected scalar column {key}")),
                    });
                }
                visible.push(array(cells))
            }
            *rows = v.clone();
            update.insert("rows".into(), array(visible));
        }
        let payload = json(update)?;
        // SAFETY: AppKit consumes the serialized view synchronously and retains no input pointer.
        if unsafe { tai_ui_update(payload.as_ptr()) } != 0 {
            return Err("cannot update AppKit window".into());
        }
        Ok(())
    }
    fn script(event: Option<Value>, buttons: &[Value]) -> R<CString> {
        let mut e = Fields::new();
        let (button, row) = if let Some(event) = event {
            let d = fields(&event)?;
            let btn = d.get("action").ok_or("expected test action")?;
            let idx = buttons
                .iter()
                .position(|x| x == btn)
                .ok_or("unknown test button")?;
            if d.contains_key("text") {
                e.insert("text".into(), text(string(d, "text", "")?));
            }
            let row = d.get("row").map(Value::int).transpose()?.unwrap_or(-1);
            if row < -1 {
                return Err("invalid test row".into());
            }
            (idx as i64, row)
        } else {
            (-1, -1)
        };
        e.insert("row".into(), Int(row));
        e.insert("button".into(), Int(button));
        json(e)
    }
    pub fn run(
        config_value: Value,
        events: Option<Value>,
        mut handler: impl FnMut(Value) -> R<Value>,
    ) -> R<Value> {
        let (settings, buttons, columns) = config(fields(&config_value)?)?;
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
            apply(view, &columns, &mut rows)?;
            let step = script_events
                .as_ref()
                .map(|a| script(a.get(index), &buttons))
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
