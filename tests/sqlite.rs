use std::{fs, process::Command};

#[test]
fn database_roundtrip() {
    let dir = std::env::temp_dir().join(format!("tai-sqlite-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let tai = env!("CARGO_BIN_EXE_tai");
    let source = dir.join("database.tai");
    fs::write(&source,r#"
fn count_rows(d: Database) -> Int {
    return db_query(d,"SELECT count(*) AS n FROM items",[])[0].n
}
path = args()[0]
db = db_open(path)
alias = db
assert_eq(db_execute(db,"CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT UNIQUE, price REAL, note TEXT)",[]),0)
sql = "INSERT INTO items(name, price, note) VALUES(?,?,?)"
assert_eq(db_execute(db,sql,["ไทย O'Reilly",1.25,na()]),1)
db_begin(db)
db_execute(db,sql,["discard",2.0,"test"])
db_rollback(db)
assert_eq(count_rows(db),1)
db_begin(db)
assert_eq(db_many(db,sql,[["two",2.5,""],["three",3.5,"ok"]]),2)
bad = attempt(db_many(db,sql,[["temp",4.5,"x"],["two",1.5,"x"]]))
assert(!bad.ok)
assert_eq(count_rows(db),3)
db_commit(db)
assert(!attempt(db_execute(db,sql,[])).ok)
assert(!attempt(db_query(db,"bad SQL",[])).ok)
assert(!attempt(db_execute(db,"DELETE FROM items; SELECT 1",[])).ok)
assert(!attempt(db_query(db,"SELECT 1 AS x, 2 AS x",[])).ok)
assert(!attempt(db_query(db,"SELECT zeroblob(1)",[])).ok)
assert(!attempt(db_query(db,"DELETE FROM items",[])).ok)
assert(!attempt(db_execute(db,"SELECT 1",[])).ok)
db_close(db)
assert(!attempt(count_rows(alias)).ok)
assert(!attempt(db_close(alias)).ok)
d = db_open(path)
assert_eq(count_rows(d),3)
rows = db_query(d,"SELECT * FROM items WHERE name = ?",["ไทย O'Reilly"])
assert_eq(rows[0].price,1.25)
assert(is_na(rows[0].note))
assert_eq(rows[0].id,1)
assert_eq(db_query(d,"SELECT ? AS n",[true])[0].n,1)
assert_eq(db_query(d,"SELECT ? AS n",[9223372036854775807])[0].n,9223372036854775807)
assert_eq(db_query(d,"SELECT name FROM items WHERE id=0",[]),[])
frame = db_frame(d,"SELECT id,price,note FROM items ORDER BY id",[])
assert_eq(nrow(frame),3)
assert_eq(sum(frame.id),6.0)
assert_eq(mean(frame.price),2.4166666666666665)
assert(is_na(frame.note[0]))
assert_eq(frame.note[1],"")
empty = db_frame(d,"SELECT id FROM items WHERE id=0",[])
assert_eq(nrow(empty),0)
mixed = db_frame(d,"SELECT 1 AS x UNION ALL SELECT 2 UNION ALL SELECT NULL UNION ALL SELECT 'ไทย'",[])
assert_eq(mixed.x[1],2)
assert(is_na(mixed.x[2]))
assert_eq(mixed.x[3],"ไทย")
assert_eq(db_many(d,"UPDATE items SET price = ? WHERE id = ?",[[8,1],[9,20],[7,2]]),2)
assert_eq(db_query(d,"SELECT price FROM items WHERE id=1",[])[0].price,8.0)
assert_eq(names(empty),["id"])
assert_eq(db_many(d,sql,[]),0)
assert(!attempt(db_many(d,sql,[["new",3.2,"a"],["invalid"]])).ok)
assert_eq(count_rows(d),3)
assert(!attempt(db_many(d,"INSERT INTO items(name) VALUES (?) RETURNING id",[])).ok)
assert_eq(db_execute(d,"UPDATE items SET price=? WHERE id=?",[2.0,1]),1)
db_begin(d)
db_execute(d,"DELETE FROM items",[])
db_close(d)
reopened = db_open(path)
assert_eq(count_rows(reopened),3)
print(rows[0].name)
db_close(reopened)
"#).unwrap();
    let run = |cmd: &mut Command| {
        let out = cmd.current_dir(&dir).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8(out.stdout).unwrap(), "ไทย O'Reilly\n");
    };
    run(Command::new(tai).args(["run", "database.tai", "run.db"]));
    // Native builds of SQLite programs are macOS-only in this version.
    let modes: &[&[&str]] = if cfg!(target_os = "macos") {
        &[&[], &["--native", "--release"]]
    } else {
        &[&[]]
    };
    for (i, mode) in modes.iter().enumerate() {
        let program = dir.join(format!("program{i}{}", std::env::consts::EXE_SUFFIX));
        let status = Command::new(tai)
            .current_dir(&dir)
            .args(["build", "database.tai", "-o"])
            .arg(&program)
            .args(*mode)
            .status()
            .unwrap();
        assert!(status.success());
        run(Command::new(&program).arg(format!("built{i}.db")));
    }
    fs::remove_dir_all(dir).unwrap();
}
