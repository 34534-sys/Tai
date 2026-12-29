// All handles are VM-local. A statement borrows its connection, is finalized or
// put aside before that borrow ends, and retains any SQLite STATIC text until unbound.
use super::{Buffer, Fields, R, Rc, Str, Value};
#[cfg(not(any(target_os = "macos", target_arch = "wasm32")))]
use libsqlite3_sys as _;
use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char, c_int, c_void},
    ptr,
};
type Handle = *mut c_void;
// macOS links the system library; other targets link the bundled static build.
#[cfg_attr(target_os = "macos", link(name = "sqlite3"))]
#[cfg_attr(target_arch = "wasm32", link(wasm_import_module = "env"))]
unsafe extern "C" {
    fn sqlite3_open(path: *const c_char, db: *mut Handle) -> c_int;
    fn sqlite3_close_v2(db: Handle) -> c_int;
    fn sqlite3_errmsg(db: Handle) -> *const c_char;
    fn sqlite3_prepare_v2(
        db: Handle,
        sql: *const c_char,
        len: c_int,
        stmt: *mut Handle,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_finalize(stmt: Handle) -> c_int;
    fn sqlite3_reset(stmt: Handle) -> c_int;
    fn sqlite3_clear_bindings(stmt: Handle) -> c_int;
    fn sqlite3_step(stmt: Handle) -> c_int;
    fn sqlite3_bind_parameter_count(stmt: Handle) -> c_int;
    fn sqlite3_bind_int64(stmt: Handle, i: c_int, x: i64) -> c_int;
    fn sqlite3_bind_double(stmt: Handle, i: c_int, x: f64) -> c_int;
    fn sqlite3_bind_null(stmt: Handle, i: c_int) -> c_int;
    fn sqlite3_bind_text(
        stmt: Handle,
        i: c_int,
        text: *const c_char,
        len: c_int,
        destroy: Option<unsafe extern "C" fn(*mut c_void)>,
    ) -> c_int;
    fn sqlite3_column_count(stmt: Handle) -> c_int;
    fn sqlite3_column_type(stmt: Handle, i: c_int) -> c_int;
    fn sqlite3_column_name(stmt: Handle, i: c_int) -> *const c_char;
    fn sqlite3_column_text(stmt: Handle, i: c_int) -> *const u8;
    fn sqlite3_column_bytes(stmt: Handle, i: c_int) -> c_int;
    fn sqlite3_column_int64(stmt: Handle, i: c_int) -> i64;
    fn sqlite3_column_double(stmt: Handle, i: c_int) -> f64;
    fn sqlite3_changes(db: Handle) -> c_int;
    fn sqlite3_total_changes(db: Handle) -> c_int;
    fn sqlite3_stmt_readonly(stmt: Handle) -> c_int;
    fn sqlite3_set_authorizer(db: Handle, ask: Option<Ask>, data: *mut c_void) -> c_int;
}
/// Whether a statement may do something: which action, and up to four names about it.
type Ask = unsafe extern "C" fn(
    *mut c_void,
    c_int,
    *const c_char,
    *const c_char,
    *const c_char,
    *const c_char,
) -> c_int;
/// For programs with `[permissions]`, whose databases must stay in the files they opened.
unsafe extern "C" fn stay(
    _: *mut c_void,
    action: c_int,
    name: *const c_char,
    _: *const c_char,
    _: *const c_char,
    _: *const c_char,
) -> c_int {
    const PRAGMA: c_int = 19;
    const ATTACH: c_int = 24;
    const DENY: c_int = 1;
    // SAFETY: SQLite gives a text that ends with a zero, or nothing if it cannot know it yet.
    let name = (!name.is_null()).then(|| unsafe { CStr::from_ptr(name) }.to_bytes());
    let denied = match action {
        // `VACUUM` attaches a database without a name, which nobody else can open.
        ATTACH => {
            let name = name.and_then(|x| std::str::from_utf8(x).ok());
            name.is_none_or(|x| super::allow::database(x).is_err())
        }
        PRAGMA => name.is_none_or(|x| x.to_ascii_lowercase().ends_with(b"_directory")),
        _ => false,
    };
    if denied { DENY } else { 0 }
}
const ROW: c_int = 100;
const DONE: c_int = 101;
pub fn signature(n: &str) -> Option<(&'static [&'static str], &'static str)> {
    Some(match n {
        "db_open" => (&["String"], "Database"),
        "db_execute" | "db_many" => (&["Database", "String", "Array"], "Int"),
        "db_frame" => (&["Database", "String", "Array"], "DataFrame"),
        "db_write" => (&["Database", "String", "DataFrame"], "Int"),
        "db_query" => (&["Database", "String", "Array"], "Array<Dict>"),
        "db_begin" | "db_commit" | "db_rollback" | "db_close" => (&["Database"], "Unit"),
        _ => return None,
    })
}
pub struct Database(RefCell<Option<Connection>>);
struct Connection {
    raw: Handle,
    /// Statements that were used and may be again, because preparing one often takes longer
    /// than running it. The last one was used last. None of them runs or has values.
    aside: RefCell<Vec<(Str, Handle)>>,
}
/// So many statements are put aside.
const MOST: usize = 16;
struct Statement<'a> {
    db: &'a Connection,
    raw: Handle,
    strings: Vec<Str>,
    /// Its text if it can be put aside.
    sql: Option<Str>,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.forget();
        // SAFETY: this is the sole owner. No live Statement can outlast it.
        unsafe {
            sqlite3_close_v2(self.raw);
        }
    }
}
impl Drop for Statement<'_> {
    fn drop(&mut self) {
        // SAFETY: the statement is owned here and strings still holds bound memory.
        // Resetting repeats the last error, which was reported before.
        unsafe {
            let Some(sql) = self.sql.take() else {
                sqlite3_finalize(self.raw);
                return;
            };
            sqlite3_reset(self.raw);
            if !self.strings.is_empty() {
                sqlite3_clear_bindings(self.raw);
            }
            let mut aside = self.db.aside.borrow_mut();
            aside.push((sql, self.raw));
            if aside.len() > MOST {
                sqlite3_finalize(aside.remove(0).1);
            }
        }
    }
}
/// The first word of a statement in capital letters.
fn verb(sql: &str) -> String {
    let word = sql.trim_start().split_ascii_whitespace().next();
    word.unwrap_or("").to_ascii_uppercase()
}
impl Connection {
    fn open(path: &str) -> R<Self> {
        let whole = super::allow::whole(path);
        let path = whole.as_deref().unwrap_or(path);
        let path = CString::new(path).map_err(|_| "NUL in database path")?;
        let mut raw = ptr::null_mut();
        // SAFETY: terminated pathname, initialized output pointer.
        let rc = unsafe { sqlite3_open(path.as_ptr(), &mut raw) };
        if raw.is_null() {
            return Err("cannot allocate SQLite handle".into());
        }
        let db = Self {
            raw,
            aside: RefCell::default(),
        };
        db.check(rc)?;
        db.command("PRAGMA foreign_keys = ON")?;
        db.erase()?;
        if whole.is_some() {
            // The folder for temporary files is on the other side of the wall.
            db.command("PRAGMA temp_store = MEMORY")?
        }
        if super::allow::limited() {
            // SAFETY: the connection is open, and `stay` needs no data.
            db.check(unsafe { sqlite3_set_authorizer(db.raw, Some(stay), ptr::null_mut()) })?
        }
        Ok(db)
    }
    /// What is deleted must not stay in the file, whatever this SQLite was made to do. Those
    /// that are attached later do the same.
    fn erase(&self) -> R<()> {
        let s = self.prepare("PRAGMA secure_delete = ON")?;
        // SAFETY: the statement is open until s is dropped, and a row has the value it answers.
        let on = unsafe { sqlite3_step(s.raw) == ROW && sqlite3_column_int64(s.raw, 0) == 1 };
        if on {
            Ok(())
        } else {
            Err("SQLite: cannot erase what is deleted".into())
        }
    }
    fn error(&self) -> String {
        // SAFETY: copy the borrowed error before another call on this connection.
        let msg = unsafe { CStr::from_ptr(sqlite3_errmsg(self.raw)) };
        format!("SQLite: {}", msg.to_string_lossy())
    }
    fn check(&self, rc: c_int) -> R<()> {
        if rc == 0 { Ok(()) } else { Err(self.error()) }
    }
    /// Ends the statements that were put aside.
    fn forget(&self) {
        for (_, raw) in self.aside.take() {
            // SAFETY: the list was the only owner.
            unsafe {
                sqlite3_finalize(raw);
            }
        }
    }
    /// A statement with its values. Takes one with the same text that was used before.
    fn ready(&self, sql: &Str, values: &Buffer) -> R<Statement<'_>> {
        let found = {
            let mut aside = self.aside.borrow_mut();
            let at = aside.iter().rposition(|(s, _)| s.as_str() == sql.as_str());
            at.map(|at| aside.remove(at))
        };
        if let Some((sql, raw)) = found {
            let mut statement = Statement {
                db: self,
                raw,
                strings: Vec::new(),
                sql: Some(sql),
            };
            if statement.bind(values).is_ok() {
                return Ok(statement);
            }
            // Something else may be wrong by now, which a new statement finds first.
            statement.sql = None
        }
        let mut statement = self.prepare(sql)?;
        // SQLite prepares these again by itself when tables change. Anything else, such as
        // PRAGMA, may change what a statement means.
        if ["SELECT", "WITH", "INSERT", "UPDATE", "DELETE", "REPLACE"].contains(&&*verb(sql)) {
            statement.sql = Some(sql.clone())
        } else {
            self.forget()
        }
        statement.bind(values)?;
        Ok(statement)
    }
    fn prepare(&self, sql: &str) -> R<Statement<'_>> {
        let sql = CString::new(sql).map_err(|_| "NUL in SQL statement")?;
        let mut raw = ptr::null_mut();
        let mut tail = ptr::null();
        // SAFETY: prepare_v2 copies SQL. tail points into sql until it is dropped.
        self.check(unsafe { sqlite3_prepare_v2(self.raw, sql.as_ptr(), -1, &mut raw, &mut tail) })?;
        if raw.is_null() {
            return Err("expected one SQL statement".into());
        }
        let statement = Statement {
            db: self,
            raw,
            strings: Vec::new(),
            sql: None,
        };
        // SAFETY: SQLite set tail to a place in sql, which ends with a zero and still lives.
        if !unsafe { CStr::from_ptr(tail) }
            .to_bytes()
            .iter()
            .all(u8::is_ascii_whitespace)
        {
            return Err("expected one SQL statement".into());
        }
        Ok(statement)
    }
    fn command(&self, sql: &str) -> R<()> {
        let mut s = self.prepare(sql)?;
        s.execute().map(drop)
    }
    /// Does all of `work` or, when it fails, nothing. Can be used inside a transaction.
    fn whole<T>(&self, name: &str, work: impl FnOnce() -> R<T>) -> R<T> {
        self.command(&format!("SAVEPOINT {name}"))?;
        let result = work().and_then(|done| self.command(&format!("RELEASE {name}")).map(|_| done));
        // A conflict with ROLLBACK can already have ended the transaction.
        if result.is_err() && self.command(&format!("ROLLBACK TO {name}")).is_ok() {
            self.command(&format!("RELEASE {name}"))?
        }
        result
    }
    /// Creates a table with the columns and rows of a DataFrame.
    fn write(&self, table: &str, df: &super::Frame) -> R<i64> {
        let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        let types = df.columns.iter().map(|(name, col)| {
            // One type for the whole column, or none when it holds several.
            let mut kind = "";
            for i in df.indices() {
                let next = match col.get(i).unwrap() {
                    Value::Missing => continue,
                    Value::Int(_) | Value::Bool(_) => " INTEGER",
                    Value::F64(_) | Value::F32(_) => " REAL",
                    Value::String(_) => " TEXT",
                    _ => return Err(format!("cannot store column '{name}' in SQLite")),
                };
                if kind.is_empty() {
                    kind = next
                } else if kind != next {
                    kind = "";
                    break;
                }
                // The other kinds of column hold one type.
                if !matches!(col.as_ref(), Buffer::Mixed(_)) {
                    break;
                }
            }
            Ok(quote(name) + kind)
        });
        let types = types.collect::<R<Vec<_>>>()?.join(", ");
        let table = quote(table);
        self.whole("tai_write", || {
            self.command(&format!("CREATE TABLE {table} ({types})"))?;
            let marks = vec!["?"; df.columns.len()].join(", ");
            let rows = df.indices().map(|i| {
                let row = df.columns.iter().map(|(_, c)| c.get(i).unwrap());
                Ok(Rc::new(Buffer::Mixed(row.collect())))
            });
            self.batch(&format!("INSERT INTO {table} VALUES ({marks})"), rows)
        })
    }
    fn batch(&self, sql: &str, rows: impl Iterator<Item = R<Rc<Buffer>>>) -> R<i64> {
        if !["INSERT", "UPDATE", "DELETE", "REPLACE"].contains(&&*verb(sql)) {
            return Err("db_many expects INSERT, UPDATE, DELETE or REPLACE".into());
        }
        let mut s = self.prepare(sql)?;
        // A batch must never silently discard RETURNING columns.
        // SAFETY: the statement is open until s is dropped.
        if unsafe { sqlite3_column_count(s.raw) } != 0 {
            return Err("db_many does not accept RETURNING".into());
        }
        self.whole("tai_batch", || {
            let mut total = 0i64;
            for (i, row) in rows.enumerate() {
                let count = row
                    .and_then(|values| s.bind(&values))
                    .and_then(|_| {
                        // DML and the lack of RETURNING columns were checked before
                        // this loop. Each completed row sets sqlite3_changes.
                        // SAFETY: the statement is open, and its strings live as long as it does.
                        if unsafe { sqlite3_step(s.raw) } != DONE {
                            return Err(self.error());
                        }
                        // SAFETY: the database is open as long as self.
                        Ok(i64::from(unsafe { sqlite3_changes(self.raw) }))
                    })
                    .map_err(|e| format!("row {}: {e}", i + 1))?;
                total = total.checked_add(count).ok_or("row count overflow")?;
            }
            // The savepoint can only end once no statement is running.
            drop(s);
            Ok(total)
        })
    }
}
impl Statement<'_> {
    fn bind(&mut self, values: &Buffer) -> R<()> {
        // SAFETY: the live statement is exclusively borrowed. Bound strings stay
        // owned until after clear_bindings or finalize, even on early return.
        unsafe {
            let count = sqlite3_bind_parameter_count(self.raw) as usize;
            if values.len() != count {
                return Err(format!(
                    "expected {count} SQL parameters, got {}",
                    values.len()
                ));
            }
            self.db.check(sqlite3_reset(self.raw))?;
            if !self.strings.is_empty() {
                self.db.check(sqlite3_clear_bindings(self.raw))?;
                self.strings.clear();
            }
            // Every slot is rebound, so numeric batches need no clearing or boxing.
            if let Buffer::Int(numbers) = values {
                for (idx, x) in numbers.iter().enumerate() {
                    self.db
                        .check(sqlite3_bind_int64(self.raw, (idx + 1) as c_int, *x))?;
                }
                return Ok(());
            }
            for (idx, value) in values.iter().enumerate() {
                let i = (idx + 1) as c_int;
                self.db.check(match value {
                    Value::Int(x) => sqlite3_bind_int64(self.raw, i, x),
                    Value::Bool(x) => sqlite3_bind_int64(self.raw, i, i64::from(x)),
                    Value::F64(x) if x.is_finite() => sqlite3_bind_double(self.raw, i, x),
                    Value::F32(x) if x.is_finite() => sqlite3_bind_double(self.raw, i, x.into()),
                    Value::Missing | Value::Unit => sqlite3_bind_null(self.raw, i),
                    Value::String(s) => {
                        let len = c_int::try_from(s.len()).map_err(|_| "SQL text too long")?;
                        let p = s.as_ptr().cast();
                        self.strings.push(s);
                        sqlite3_bind_text(self.raw, i, p, len, None)
                    }
                    _ => return Err(format!("unsupported SQL parameter {i}")),
                })?;
            }
        }
        Ok(())
    }
    fn execute(&mut self) -> R<i64> {
        // SAFETY: statement and its connection are live, no intervening VM calls.
        unsafe {
            if sqlite3_column_count(self.raw) != 0 {
                return Err("use db_query for result columns".into());
            }
            let before = sqlite3_total_changes(self.db.raw);
            if sqlite3_step(self.raw) != DONE {
                return Err(self.db.error());
            }
            Ok(if sqlite3_total_changes(self.db.raw) == before {
                0
            } else {
                i64::from(sqlite3_changes(self.db.raw))
            })
        }
    }
    fn column(&self, i: c_int) -> R<Value> {
        // SAFETY: called only for a current row and a valid column. Copy text
        // before stepping or converting other columns, preserving interior NULs.
        unsafe {
            Ok(match sqlite3_column_type(self.raw, i) {
                1 => Value::Int(sqlite3_column_int64(self.raw, i)),
                2 => {
                    let x = sqlite3_column_double(self.raw, i);
                    if !x.is_finite() {
                        return Err("non-finite SQLite value".into());
                    }
                    Value::F64(x)
                }
                3 => {
                    let p = sqlite3_column_text(self.raw, i);
                    if p.is_null() {
                        return Err(self.db.error());
                    }
                    let len = sqlite3_column_bytes(self.raw, i) as usize;
                    let text = std::str::from_utf8(std::slice::from_raw_parts(p, len))
                        .map_err(|_| "SQLite text is not UTF-8")?;
                    Value::String(text.into())
                }
                5 => Value::Missing,
                _ => return Err("SQLite BLOB is unsupported, select hex(column)".into()),
            })
        }
    }
    fn query(&mut self, frame: bool) -> R<Value> {
        // SAFETY: read-only statement, each SQLITE_ROW is consumed before stepping.
        unsafe {
            if sqlite3_stmt_readonly(self.raw) == 0 || sqlite3_column_count(self.raw) == 0 {
                return Err("db_query expects a read-only query with columns".into());
            }
            let mut step = sqlite3_step(self.raw);
            if step != ROW && step != DONE {
                return Err(self.db.error());
            }
            // The first step may recompile a statement if the schema changed.
            let mut keys = Vec::new();
            for i in 0..sqlite3_column_count(self.raw) {
                let p = sqlite3_column_name(self.raw, i);
                if p.is_null() {
                    return Err(self.db.error());
                }
                let key = CStr::from_ptr(p)
                    .to_str()
                    .map_err(|_| "invalid SQLite column name")?
                    .to_owned();
                if keys.contains(&key) {
                    return Err(format!("duplicate column {key}, use AS"));
                }
                keys.push(key);
            }
            if frame {
                let mut columns: Vec<_> = keys
                    .into_iter()
                    .map(|k| (k, Rc::new(Buffer::Mixed(Vec::new()))))
                    .collect();
                while step == ROW {
                    for (i, (_, column)) in columns.iter_mut().enumerate() {
                        let i = i as c_int;
                        // SQLite columns can change type per row. Only take the
                        // unboxed path if this value matches the existing column.
                        match (Rc::get_mut(column), sqlite3_column_type(self.raw, i)) {
                            (Some(Buffer::Int(v)), 1) => v.push(sqlite3_column_int64(self.raw, i)),
                            (Some(Buffer::Real(v)), 2) => {
                                let x = sqlite3_column_double(self.raw, i);
                                if !x.is_finite() {
                                    return Err("non-finite SQLite value".into());
                                }
                                v.push(x);
                            }
                            _ => Buffer::write(column, None, &self.column(i)?),
                        }
                    }
                    step = sqlite3_step(self.raw);
                }
                if step != DONE {
                    return Err(self.db.error());
                }
                // Those that started with a missing value.
                for (_, column) in &mut columns {
                    if let Some(Buffer::Mixed(v)) = Rc::get_mut(column) {
                        *column = Rc::new(std::mem::take(v).into())
                    }
                }
                return Ok(Value::Frame(Rc::new(super::Frame {
                    columns,
                    rows: None,
                    group: Vec::new(),
                })));
            }
            let keys: Vec<Rc<str>> = keys.into_iter().map(Rc::from).collect();
            let mut rows = Vec::new();
            while step == ROW {
                let mut fields = Fields::new();
                for (i, key) in keys.iter().enumerate() {
                    fields.insert(key.clone(), self.column(i as c_int)?);
                }
                rows.push(Value::Dict(Rc::new(fields)));
                step = sqlite3_step(self.raw);
            }
            if step != DONE {
                return Err(self.db.error());
            }
            Ok(Value::Array(Rc::new(rows.into())))
        }
    }
}
pub fn call(n: &str, v: &[Value]) -> R<Value> {
    if cfg!(target_arch = "wasm32") {
        return Err("a web page has no databases".into());
    }
    if let ("db_open", [Value::String(path)]) = (n, v) {
        super::allow::database(path)?;
        return Ok(Value::Database(Rc::new(Database(RefCell::new(Some(
            Connection::open(path)?,
        ))))));
    }
    let [Value::Database(db), args @ ..] = v else {
        return Err(format!("invalid arguments to {n}"));
    };
    let mut guard = db.0.borrow_mut();
    let db = guard.as_ref().ok_or("database is closed")?;
    match (n, args) {
        ("db_close", []) => {
            guard.take();
        }
        ("db_begin", []) => db.command("BEGIN")?,
        ("db_commit", []) => db.command("COMMIT")?,
        ("db_rollback", []) => db.command("ROLLBACK")?,
        ("db_many", [Value::String(sql), Value::Array(rows)]) => {
            let rows = rows.iter().map(|row| match row {
                Value::Array(values) => Ok(values),
                _ => Err("expected Array".into()),
            });
            return db.batch(sql, rows).map(Value::Int);
        }
        ("db_write", [Value::String(table), Value::Frame(df)]) => {
            return db.write(table, df).map(Value::Int);
        }
        ("db_frame" | "db_query" | "db_execute", [Value::String(sql), Value::Array(values)]) => {
            let mut s = db.ready(sql, values)?;
            return if n != "db_execute" {
                s.query(n == "db_frame")
            } else {
                s.execute().map(Value::Int)
            };
        }
        _ => return Err(format!("invalid arguments to {n}")),
    }
    Ok(Value::Unit)
}
