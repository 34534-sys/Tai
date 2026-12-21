use std::{
    ffi::{CString, c_char, c_void},
    ptr::null_mut,
    time::Instant,
};
type P = *mut c_void;
#[link(name = "sqlite3")]
unsafe extern "C" {
    fn sqlite3_open(path: *const c_char, out: *mut P) -> i32;
    fn sqlite3_close(db: P) -> i32;
    fn sqlite3_prepare_v2(
        db: P,
        sql: *const c_char,
        len: i32,
        out: *mut P,
        tail: *mut *const c_char,
    ) -> i32;
    fn sqlite3_step(stmt: P) -> i32;
    fn sqlite3_finalize(stmt: P) -> i32;
    fn sqlite3_reset(stmt: P) -> i32;
    fn sqlite3_bind_int64(stmt: P, i: i32, x: i64) -> i32;
    fn sqlite3_column_int64(stmt: P, i: i32) -> i64;
}
fn main() {
    let file = CString::new(std::env::args().nth(1).unwrap()).unwrap();
    // Single-owner benchmark. Finalize each statement before closing the connection.
    unsafe {
        let mut db = null_mut();
        assert_eq!(sqlite3_open(file.as_ptr(), &mut db), 0);
        let prepare = |sql: &str| {
            let text = CString::new(sql).unwrap();
            let mut stmt = null_mut();
            assert_eq!(
                sqlite3_prepare_v2(db, text.as_ptr(), -1, &mut stmt, null_mut()),
                0
            );
            stmt
        };
        let cmd = |sql| {
            let s = prepare(sql);
            assert_eq!(sqlite3_step(s), 101);
            assert_eq!(sqlite3_finalize(s), 0);
        };
        cmd("CREATE TABLE items (id INTEGER PRIMARY KEY, amount INTEGER)");
        let rows: Vec<_> = (0..50000).map(|i| (i, i % 1000)).collect();
        let start = Instant::now();
        cmd("BEGIN");
        let s = prepare("INSERT INTO items VALUES (?, ?)");
        for &(i, x) in &rows {
            assert_eq!(sqlite3_bind_int64(s, 1, i), 0);
            assert_eq!(sqlite3_bind_int64(s, 2, x), 0);
            assert_eq!(sqlite3_step(s), 101);
            assert_eq!(sqlite3_reset(s), 0);
        }
        assert_eq!(sqlite3_finalize(s), 0);
        cmd("COMMIT");
        let mid = Instant::now();
        let s = prepare("SELECT id,amount FROM items ORDER BY id");
        let mut items = Vec::new();
        loop {
            match sqlite3_step(s) {
                100 => items.push((sqlite3_column_int64(s, 0), sqlite3_column_int64(s, 1))),
                101 => break,
                _ => panic!("read failed"),
            }
        }
        assert_eq!(sqlite3_finalize(s), 0);
        let total: i64 = items.iter().map(|x| x.1).sum();
        println!(
            "{} {} {} {}",
            (mid - start).as_secs_f64() * 1000.,
            mid.elapsed().as_secs_f64() * 1000.,
            items.len(),
            total
        );
        assert_eq!(sqlite3_close(db), 0);
    }
}
