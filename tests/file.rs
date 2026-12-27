// code/file.tai, elf.tai and pe.tai: programs written byte by byte, with machine code from code/make.tai.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
/// A folder with everything in `code` and a program next to it.
fn dir(name: &str, program: &str) -> Dir {
    let path = std::env::temp_dir().join(format!("tai-file-{}-{name}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("code");
    for f in fs::read_dir(from).unwrap() {
        let f = f.unwrap();
        fs::copy(f.path(), path.join(f.file_name())).unwrap();
    }
    fs::write(path.join("main.tai"), program).unwrap();
    Dir(path)
}
/// No compiler, assembler, linker or codesign is in this PATH.
fn run(d: &Dir, args: &[&str], mode: &str) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
    c.current_dir(&d.0).env("PATH", "/bin").env("TAI_JIT", mode);
    c.args(["run", "main.tai"]).args(args).output().unwrap()
}
fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}
/// Writes the program in every way, checks the file with the tools of the system, and runs it.
fn written(d: &Dir, args: &[&str]) -> Output {
    let mut all = vec![];
    for mode in ["always", "off"] {
        let _ = fs::remove_file(d.0.join("out"));
        let o = run(d, args, mode);
        assert!(o.status.success(), "{}", text(&o));
        all.push(fs::read(d.0.join("out")).unwrap())
    }
    assert!(all[0] == all[1], "not the same bytes");
    for (tool, args) in [
        ("codesign", &["--verify", "--strict", "out"][..]),
        ("otool", &["-l", "out"]),
        ("dyld_info", &["-fixups", "out"]),
    ] {
        let o = Command::new(tool).args(args).current_dir(&d.0).output();
        let o = o.unwrap();
        assert!(o.status.success(), "{tool}: {}", text(&o));
        assert!(!text(&o).contains("malformed"), "{tool}: {}", text(&o));
    }
    Command::new(d.0.join("out")).output().unwrap()
}
const END: &str = r#"
write_bytes("out", mac_program(p, "out"))
run("chmod", ["+x", "out"])
"#;

#[test]
fn the_sum_is_the_known_one() {
    let d = dir(
        "sum",
        "import sha256\nfor n in [0, 3, 55, 56, 64, 1000] {\n    var x: Array<Int> = []\n    for i in 0..n { x = push(x, (i * 7 + 97) % 256) }\n    var s = \"\"\n    for b in sha256(x) { s = s + str(b) + \" \" }\n    print(s)\n}\n",
    );
    let o = run(&d, &[], "always");
    let mut wanted = String::new();
    for n in [0, 3, 55, 56, 64, 1000] {
        let bytes: Vec<u8> = (0..n).map(|i| ((i * 7 + 97) % 256) as u8).collect();
        fs::write(d.0.join("x"), bytes).unwrap();
        let o = Command::new("shasum")
            .args(["-a", "256", "x"])
            .current_dir(&d.0)
            .output();
        let hex = text(&o.unwrap());
        for i in 0..32 {
            let byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap();
            wanted += &format!("{byte} ")
        }
        wanted += "\n"
    }
    assert_eq!(text(&o), wanted);
}
#[test]
fn the_smallest_program_only_ends() {
    let src = format!(
        "import arm64\nimport file\np = Program(0, fours([a_movz(0, 7, 0), a_ret()]), 0, [], 0, [], [], [], 0){END}"
    );
    let o = written(&dir("small", &src), &[]);
    assert_eq!(o.status.code(), Some(7), "{}", text(&o));
}
/// n < 2, fib(n - 1), fib(n - 2) and the sum; the numbers are those of code/body.tai.
const FIB: &str = "\
types = [3, 3, 0, 3, 3, 3, 3, 3, 3]
blocks = [0, 3, 0, 1, 0, 3, 4, 0, 0, 0, 4, 11, 0, 0, 0]
insts = [
    1, 3, 1, -1, -1, -1, 2, -1,
    15, 0, 2, 0, 1, -1, 11, -1,
    39, 3, -1, 2, -1, -1, 0, 0,
    40, 3, -1, -1, -1, -1, 0, 4,
    1, 3, 3, -1, -1, -1, 1, -1,
    4, 3, 4, 0, 3, -1, 0, -1,
    36, 3, 5, -1, -1, -1, 0, 7,
    4, 3, 6, 0, 1, -1, 0, -1,
    36, 3, 7, -1, -1, -1, 0, 10,
    3, 3, 8, 5, 7, -1, 0, -1,
    40, 3, -1, -1, -1, -1, 0, 13
]
pool = [1, 0, 2, 0, 1, 0, 0, 1, 4, 1, 1, 6, 1, 1, 8, 0]
";
/// `fib` goes through the maker. The rest calls functions of the system, reads an address in
/// the data, and writes to memory that is not in the file.
#[test]
fn a_program_with_data_and_functions_of_the_system() {
    let src = r#"import arm64
import make
import file
FIB
fib = make_code(types, blocks, insts, pool, 0)
if fib.error != "" { fail(fib.error) }
var words = fib.words
for i in 0..len(fib.calls) / 2 { words[fib.calls[2 * i]] = a_bl(0 - fib.calls[2 * i]) }
start = len(words)
var links: Array<Int> = []
fn page(d: Int) -> Int = 0x90000000 + d
words = push(words, a_stp_down(0, 30, 19, 31, -16))
words = push(words, a_movz(0, 27, 0))
words = push(words, a_bl(0 - len(words)))
words = push(words, a_mov(1, 19, 0))
// ที่ว่างท้ายข้อมูลเริ่มเป็นศูนย์ เขียนแล้วอ่านกลับ
links = push(push(push(links, 4 * len(words)), 1), 40000)
words = push(push(words, page(9)), a_add_by(1, 9, 9, 0))
words = push(words, a_ldr(3, 10, 9, 0))
words = push(words, a_add(1, 10, 10, 19, 0))
words = push(words, a_str(3, 10, 9, 0))
words = push(words, a_ldr(3, 10, 9, 0))
// printf ของ Mac รับค่าที่ไม่รู้จำนวนใน stack
words = push(words, a_sub_by(1, 31, 31, 16))
words = push(words, a_str(3, 10, 31, 0))
// ที่อยู่ของข้อความอ่านจากข้อมูล ไม่ได้เขียนในโค้ด
links = push(push(push(links, 4 * len(words)), 1), 0)
words = push(push(words, page(8)), a_add_by(1, 8, 8, 0))
words = push(words, a_ldr(3, 0, 8, 0))
links = push(push(push(links, 4 * len(words)), 2), 1)
words = push(push(words, page(15)), a_ldr(3, 15, 15, 0))
words = push(words, a_blr(15))
words = push(words, a_add_by(1, 31, 31, 16))
words = push(words, a_movz(0, 3, 0))
links = push(push(push(links, 4 * len(words)), 2), 0)
words = push(push(words, page(15)), a_ldr(3, 15, 15, 0))
words = push(words, a_blr(15))
var data = eights([24])
data = padded(data, 24)
data = push(all_bytes([data, to_bytes("fib %ld สวัสดี\n")]), 0)
p = Program(0, fours(words), 4 * start, data, 50000, [0], ["exit", "printf"], links, 0)"#;
    let o = written(
        &dir("data", &format!("{}{END}", src.replace("FIB\n", FIB))),
        &[],
    );
    assert_eq!(text(&o), "fib 196418 สวัสดี\n");
    assert_eq!(o.status.code(), Some(3));
}
fn has_rosetta() -> bool {
    let mut c = Command::new("arch");
    let has = c.args(["-x86_64", "/usr/bin/true"]).status();
    let has = has.unwrap().success();
    if !has {
        eprintln!("not tried: this Mac has no Rosetta")
    }
    has
}
/// The same for x86-64. Rosetta runs it, which not every Mac has.
#[test]
fn a_program_for_the_other_cpu() {
    let mut c = Command::new("arch");
    if !c
        .args(["-x86_64", "/usr/bin/true"])
        .status()
        .unwrap()
        .success()
    {
        eprintln!("not tried: this Mac has no Rosetta");
        return;
    }
    let src = r#"import x64
import make64
import file
FIB
fib = make_code64(1, types, blocks, insts, pool, 0)
if fib.error != "" { fail(fib.error) }
var code = fib.bytes
for i in 0..len(fib.calls) / 2 { for k, b in some_bytes(0 - fib.calls[2 * i] - 4, 4) { code[fib.calls[2 * i] + k] = b } }
start = len(code)
var links: Array<Int> = []
code = all_bytes([code, x_push(3), x_constant(7, 27)])
code = all_bytes([code, x_call(0 - len(code) - 5), x_mov(1, 3, 0)])
// ที่ว่างท้ายข้อมูลเริ่มเป็นศูนย์ เขียนแล้วอ่านกลับ
code = all_bytes([code, x_lea_near(1, 0)])
links = all_bytes([links, [len(code) - 4, 3, 40000]])
code = all_bytes([code, x_load(3, 6, 1, -1, 0, 0), x_add(1, 6, 3), x_store(3, 6, 1, -1, 0, 0), x_load(3, 6, 1, -1, 0, 0)])
// ที่อยู่ของข้อความอ่านจากข้อมูล ไม่ได้เขียนในโค้ด
code = all_bytes([code, x_load_near(7, 0)])
links = all_bytes([links, [len(code) - 4, 3, 0]])
code = all_bytes([code, x_constant(0, 0), x_load_near(11, 0)])
links = all_bytes([links, [len(code) - 4, 4, 1]])
code = all_bytes([code, x_call_at(11), x_constant(7, 3), x_load_near(11, 0)])
links = all_bytes([links, [len(code) - 4, 4, 0]])
code = all_bytes([code, x_call_at(11)])
var data = padded(eights([24]), 24)
data = push(all_bytes([data, to_bytes("fib %ld สวัสดี\n")]), 0)
p = Program(1, code, start, data, 50000, [0], ["exit", "printf"], links, 0)"#;
    let src = src.replace("FIB\n", FIB);
    let o = written(&dir("other", &format!("{src}{END}")), &[]);
    assert_eq!(text(&o), "fib 196418 สวัสดี\n");
    assert_eq!(o.status.code(), Some(3));
}
/// Runs a program of Linux or Windows with `tests/load.c`, and lets another tool read the file.
fn loaded(d: &Dir, cpu: &str, wanted: &str) {
    let mut all = vec![];
    for mode in ["always", "off"] {
        let _ = fs::remove_file(d.0.join("out"));
        let o = run(d, &[], mode);
        assert!(o.status.success(), "{}", text(&o));
        all.push(fs::read(d.0.join("out")).unwrap())
    }
    assert!(all[0] == all[1], "not the same bytes");
    let mut c = Command::new("objdump");
    c.args(["-p", "out"]);
    let o = c.current_dir(&d.0).output().unwrap();
    assert!(o.status.success() && o.stderr.is_empty(), "{}", text(&o));
    assert!(text(&o).contains(wanted), "{}", text(&o));
    let load = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/load.c");
    let mut c = Command::new("clang");
    c.args(["-w", "-O1", "-arch", cpu, "-o", "load"]).arg(load);
    let o = c.current_dir(&d.0).output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    let mut c = Command::new(d.0.join("load"));
    let o = c.arg("out").current_dir(&d.0).output().unwrap();
    assert_eq!(text(&o), "สวัสดี\n");
    // fib(20) % 256 and what the empty memory gave back
    assert_eq!(o.status.code(), Some((6765 % 256) + 5));
}
/// For Linux: `fib(20)`, five in memory that is not in the file, and a text by its address.
#[test]
fn a_program_for_linux() {
    let arm = r#"import arm64
import make
import elf
import file
FIB
fib = make_code(types, blocks, insts, pool, 0)
if fib.error != "" { fail(fib.error) }
var words = fib.words
for i in 0..len(fib.calls) / 2 { words[fib.calls[2 * i]] = a_bl(0 - fib.calls[2 * i]) }
start = len(words)
var links: Array<Int> = []
fn page(d: Int) -> Int = 0x90000000 + d
links = push(push(push(links, 4 * len(words)), 1), 40000)
words = push(push(words, page(20)), a_add_by(1, 20, 20, 0))
words = push(push(words, a_movz(9, 5, 0)), a_str(3, 9, 20, 0))
words = push(words, a_movz(0, 1, 0))
links = push(push(push(links, 4 * len(words)), 1), 0)
words = push(push(words, page(8)), a_add_by(1, 8, 8, 0))
words = push(push(words, a_ldr(3, 1, 8, 0)), a_movz(2, 19, 0))
links = push(push(push(links, 4 * len(words)), 2), 1)
words = push(push(push(words, page(15)), a_ldr(3, 15, 15, 0)), a_blr(15))
words = push(words, a_movz(0, 20, 0))
words = push(words, a_bl(0 - len(words)))
words = push(push(words, a_ldr(3, 9, 20, 0)), a_uxtb(0, 0))
words = push(words, a_add(1, 0, 0, 9, 0))
links = push(push(push(links, 4 * len(words)), 2), 0)
words = push(push(push(words, page(15)), a_ldr(3, 15, 15, 0)), a_blr(15))
data = all_bytes([eights([8]), to_bytes("สวัสดี\n")])
p = Program(0, fours(words), 4 * start, data, 50000, [0], ["exit", "write"], links, 0)
write_bytes("out", linux_program(p))
"#;
    let d = dir("linux-arm", &arm.replace("FIB\n", FIB));
    loaded(&d, "arm64", "libc.so.6");
    if has_rosetta() {
        let src = OTHER.replace("FIB\n", FIB).replace("CPU", "1") + LINUX;
        loaded(&dir("linux-x64", &src), "x86_64", "libc.so.6")
    }
}
#[test]
fn a_program_for_windows() {
    if has_rosetta() {
        let src = OTHER.replace("FIB\n", FIB).replace("CPU", "2") + WINDOWS;
        loaded(&dir("windows", &src), "x86_64", "KERNEL32.dll")
    }
}
/// `fib` for x86-64. `CPU` is 1 for calls as in Linux and 2 for those of Windows.
const OTHER: &str = r#"import x64
import make64
import elf
import pe
import file
FIB
fib = make_code64(CPU, types, blocks, insts, pool, 0)
if fib.error != "" { fail(fib.error) }
var code = fib.bytes
for i in 0..len(fib.calls) / 2 { for k, b in some_bytes(0 - fib.calls[2 * i] - 4, 4) { code[fib.calls[2 * i] + k] = b } }
start = len(code)
var links: Array<Int> = []
data = all_bytes([eights([8]), to_bytes("สวัสดี\n")])
"#;
const LINUX: &str = r#"
code = all_bytes([code, x_lea_near(3, 0)])
links = all_bytes([links, [len(code) - 4, 3, 40000]])
code = all_bytes([code, x_store_by(3, 3, -1, 0, 0, 5), x_constant(7, 1), x_load_near(6, 0)])
links = all_bytes([links, [len(code) - 4, 3, 0]])
code = all_bytes([code, x_constant(2, 19), x_load_near(0, 0)])
links = all_bytes([links, [len(code) - 4, 4, 1]])
code = all_bytes([code, x_call_at(0), x_constant(7, 20)])
code = all_bytes([code, x_call(0 - len(code) - 5), x_movzx(7, 0), x_load(3, 1, 3, -1, 0, 0), x_add(1, 7, 1), x_load_near(0, 0)])
links = all_bytes([links, [len(code) - 4, 4, 0]])
code = all_bytes([code, x_call_at(0)])
p = Program(1, code, start, data, 50000, [0], ["exit", "write"], links, 0)
write_bytes("out", linux_program(p))
"#;
const WINDOWS: &str = r#"
code = all_bytes([code, x_by(5, 1, 4, 56), x_lea_near(3, 0)])
links = all_bytes([links, [len(code) - 4, 3, 40000]])
code = all_bytes([code, x_constant(1, -5), x_load_near(0, 0)])
links = all_bytes([links, [len(code) - 4, 4, 3]])
code = all_bytes([code, x_call_at(0), x_store(3, 0, 3, -1, 0, 0), x_constant(1, -11), x_load_near(0, 0)])
links = all_bytes([links, [len(code) - 4, 4, 1]])
code = all_bytes([code, x_call_at(0), x_mov(1, 1, 0), x_load_near(2, 0)])
links = all_bytes([links, [len(code) - 4, 3, 0]])
code = all_bytes([code, x_constant(8, 19), x_lea(9, 4, -1, 0, 48), x_store_by(3, 4, -1, 0, 32, 0), x_load_near(0, 0)])
links = all_bytes([links, [len(code) - 4, 4, 2]])
code = all_bytes([code, x_call_at(0), x_constant(1, 20)])
code = all_bytes([code, x_call(0 - len(code) - 5), x_movzx(1, 0), x_load(3, 2, 3, -1, 0, 0), x_add(1, 1, 2), x_load_near(0, 0)])
links = all_bytes([links, [len(code) - 4, 4, 0]])
code = all_bytes([code, x_call_at(0)])
p = Program(1, code, start, data, 50000, [0], ["KERNEL32.dll:ExitProcess", "KERNEL32.dll:GetStdHandle", "KERNEL32.dll:WriteFile", "_abs64"], links, 0)
write_bytes("out", windows_program(p, false))
"#;
