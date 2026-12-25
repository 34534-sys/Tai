// Native programs against the interpreter.
use crate::{check, compiler, hot::tests as made, parser, pool};
use std::{fs, path::Path, process::Command};

/// Another name for all uses of a word.
fn renamed(src: &str, old: &str, new: &str) -> String {
    let inside = |c: char| c.is_alphanumeric() || c == '_';
    let (mut out, mut rest) = (String::new(), src);
    while let Some(at) = rest.find(old) {
        let (before, after) = (&rest[..at], &rest[at + old.len()..]);
        let alone = !before.ends_with(inside) && !after.starts_with(inside);
        out += before;
        out += if alone { new } else { old };
        rest = after
    }
    out + rest
}
/// One program that runs all of them as functions, because the runtime takes most of the
/// time to compile. Each gives its variables, or the error that ends it.
fn together(programs: &[String], result: &Path) -> (String, usize) {
    let (mut functions, mut calls) = (String::new(), String::new());
    let mut count = 0;
    for (i, src) in programs.iter().enumerate() {
        let block = parser::parse(src).unwrap();
        if check::program(&block).is_err() {
            continue;
        }
        count += 1;
        let (mut src, mut names) = (src.clone(), vec![]);
        for (_, s) in &block {
            match s {
                parser::Stmt::Def(n, _) | parser::Stmt::Struct(n, _) => {
                    src = renamed(&src, n, &format!("{n}_{i}"))
                }
                parser::Stmt::Bind(n, ..) if !names.contains(&&**n) => names.push(n),
                _ => {}
            }
        }
        // A statement goes on to the line of the next one.
        let lines: Vec<_> = src.lines().collect();
        let mut main = String::new();
        for (k, (line, s)) in block.iter().enumerate() {
            let end = block.get(k + 1).map_or(lines.len(), |next| next.0 - 1);
            let to = match s {
                parser::Stmt::Def(..) | parser::Stmt::Struct(..) => &mut functions,
                _ => &mut main,
            };
            *to += &lines[line - 1..end].join("\n");
            to.push('\n')
        }
        let names = names.join(", ");
        functions += &format!("fn program_{i}() {{\n{main}return [{names}]\n}}\n");
        calls += &format!("all = push(all, \"{i} \" + str(attempt(program_{i}())))\n")
    }
    let result = result.to_str().unwrap().replace('\\', "/");
    let end = format!("write_text(\"{result}\", join(all, \"\\n\"))\n");
    (format!("{functions}var all = [\"\"]\n{calls}{end}"), count)
}
fn same(dir: &Path, programs: &[String]) -> usize {
    fs::create_dir(dir).unwrap();
    let [plain, native] = ["plain", "native"].map(|mode| dir.join(mode));
    let (src, count) = together(programs, &plain);
    assert_eq!(made::plainly(&src), "");
    let (src, _) = together(programs, &native);
    let (file, app) = (dir.join("main.tai"), dir.join("main.exe"));
    fs::write(&file, src).unwrap();
    let [file, exe] = [&file, &app].map(|p| p.to_str().unwrap());
    let args = ["build", file, "--native", "-o", exe].map(String::from);
    compiler::command(&args, false).unwrap();
    let out = Command::new(&app).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let [plain, native] = [plain, native].map(|p| fs::read_to_string(p).unwrap());
    let shown = plain.lines().count();
    assert!(shown > count && native.lines().count() == shown);
    for (a, b) in plain.lines().zip(native.lines()) {
        if a != b {
            let i: usize = a.split(' ').next().unwrap().parse().unwrap_or(0);
            panic!("interpreter: {a}\n     native: {b}\n{}", programs[i])
        }
    }
    count
}
/// Runs some of them at the same time, and gives how many pass the check that comes first.
fn all_same(name: &str, all: &[String]) -> usize {
    let dir = std::env::temp_dir().join(format!("tai-rust-{name}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let count: usize = std::thread::scope(|s| {
        let dir = &dir;
        let parts = all.chunks(all.len().div_ceil(4)).enumerate();
        let work = |(i, some): (usize, _)| {
            let dir = dir.join(i.to_string());
            s.spawn(move || pool::tests::deep(|| same(&dir, some)))
        };
        let parts: Vec<_> = parts.map(work).collect();
        parts.into_iter().map(|p| p.join().unwrap()).sum()
    });
    fs::remove_dir_all(dir).unwrap();
    count
}
#[test]
fn native_programs_match_the_interpreter() {
    let from = std::env::var("TAI_SEED").map_or(0, |x| x.parse().unwrap());
    let all = made::programs(from..from + 60);
    // The others have a mistake that shows before they run.
    let count = all_same("random", &all);
    assert!(count * 4 > all.len() * 3, "{count} of {}", all.len())
}
/// What was written for machine code goes wrong in the same places here.
#[test]
fn native_programs_by_hand() {
    let all = [made::numbers(), made::grids(), made::calls()].concat();
    assert_eq!(all_same("hand", &all), all.len())
}
