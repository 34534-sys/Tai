# Tai ชุดที่ 1 "เขียนง่าย" Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** ให้ Tai รับชื่อภาษาไทยครบ มี `else if`, `break`, `continue`, `*=`, `/=` คำสั่งตัวเลขและข้อความ และข้อความ error ที่ชี้จุดผิดชัดขึ้น

**Architecture:** parser แปลง `else if` เป็น `if` ใน `else` และเพิ่ม `Stmt::Break`/`Stmt::Continue` ตัวรันส่งผลของคำสั่งเป็น `enum Flow` ส่วน Native สร้าง `break;`/`continue;` ใน Rust คำสั่งใหม่เจ็ดตัวอยู่ใน `src/text.rs` ไฟล์เดียวและใช้ร่วมกันทุกโหมด

**Tech Stack:** Rust 2024, `unicode-ident` 1.0.27 (มีใน Cargo.lock อยู่แล้ว), Python 3 สำหรับสคริปต์ตรวจ

**สเปก:** `docs/superpowers/specs/2026-12-22-tai-easy-syntax-design.md`

**โค้ดของแต่ละงาน:** อยู่ใน `docs/superpowers/plans/2026-12-22-tai-easy-syntax/0N-*.patch` ครบทั้งโค้ดและเทสต์ ทำจาก commit `0c4a970` ตรวจแล้วว่าใช้กับ `731efd3` ได้ (ต่างกันเฉพาะไฟล์ CI) และต้องใช้ตามลำดับ

## Global Constraints

- ไม่ commit, push, tag, เผยแพร่ หรือออกรุ่นจนกว่าเจ้าของสั่งให้ทำขั้นนั้น และไม่เปลี่ยนเลขรุ่นเอง (เสนอ 0.2.1)
- เริ่มเมื่อ CI ของ 0.2.0 ผ่าน ใช้สาขาแยกจาก `731efd3` หรือ commit ที่แก้ CI แล้ว เก็บ origin เดิม ปลายทางต้องเป็น `34534-sys/Tai`
- รักษาไฟล์ของผู้ใช้ ห้าม `git add dist/ target/ .superpowers/`
- พื้นที่ว่างต่ำกว่า 700 MB ให้หยุด ใช้ `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0` และไม่รัน cargo build พร้อมกันหลายตัว
- `break` และ `continue` เป็นคำสงวน ความลึกของไวยากรณ์ไม่เกิน 64 ชั้น
- ฟังก์ชันของผู้ใช้ที่ชื่อเดียวกับคำสั่งใหม่ต้องชนะในทุกโหมด
- ไม่เปลี่ยนรหัส error เดิม และผลใน `tests/golden` เดิมต้องไม่เปลี่ยน
- ความเร็วหรือ RAM แย่ลงเกิน 5% ต้องวัดซ้ำและอธิบาย

## แผนที่ไฟล์

| ไฟล์ | หน้าที่ | งาน |
|---|---|---|
| `src/parser.rs` | กฎชื่อ, `else if`, assignment, break/continue, หาวงเล็บที่เปิดค้าง | 1, 2, 3, 5 |
| `src/main.rs` | `Flow` และเรียก `text::call` | 3, 4 |
| `src/compiler.rs` | สร้าง Native, ตรวจชนิด, เลขบรรทัดชั้นในสุด | 3, 4, 5 |
| `src/text.rs` (ใหม่) | `int round fixed replace starts_with ends_with slice` | 4 |
| `src/editor.rs`, `src/fmt.rs` | คำแนะนำ, completion, hover, จัดรูปแบบ | 1 ถึง 4 |
| `editors/vscode/extension/tai.tmLanguage.json` | สีของคำใหม่และชื่อไทย | 1, 3 |
| `tests/cases.rs`, `tests/cases/` (ใหม่) | ชุดถูก 22, ชุดผิด 25 และชุดที่แก้ตามคำแนะนำ | 6 |
| `scripts/check_fixed.py`, `benchmarks/syntax/compare.py` (ใหม่) | เทียบ Python และวัดความเร็ว | 6, 8 |
| `examples/basics.tai`, คู่มือ, `scripts/check_lsp.py` | ตัวอย่าง เอกสาร LSP ภาษาไทย | 7 |

## ขั้นเตรียม

- [ ] **ตรวจฐาน**

```bash
cd ~/Documents/Tai && git status --short && git log --oneline -1 && git remote -v && df -h .
```

Expected: HEAD `731efd3` หรือ commit แก้ CI ต่อจากนั้น มีเฉพาะไฟล์ untracked ที่รู้จัก (`dist/`, เอกสารใน `docs/superpowers/`) ถ้า HEAD เปลี่ยน ให้ลอง `git apply --check` ทีละไฟล์ก่อน

- [ ] **สร้างสาขา** โดยใช้ skill superpowers:using-git-worktrees ชื่อสาขา `feat/easy-syntax` ฐานเป็น HEAD ที่ CI ผ่าน เอกสารแผนยังไม่ถูก commit จึงให้อ้าง patch จาก checkout หลัก

```bash
export P=$HOME/Documents/Tai/docs/superpowers/plans/2026-12-22-tai-easy-syntax CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
git apply --check $P/01-thai-names.patch
```

## วิธีทำงานที่ 1 ถึง 5

ทุกงานใช้ลำดับเดียวกัน: ใส่เทสต์ก่อน ดูให้ตก ใส่โค้ด ดูให้ผ่าน อ่าน patch ก่อนใช้ทุกครั้ง งานจบเมื่อคำสั่งสุดท้ายผ่าน แล้วหยุดให้ตรวจ diff ส่วนการ commit รอคำสั่งเจ้าของ

---

### Task 1: ชื่อภาษาไทย

**Files:** Modify `Cargo.toml`, `Cargo.lock`, `src/{parser,editor,fmt}.rs`, `editors/vscode/extension/tai.tmLanguage.json` • Test `tests/editor.rs`

**Interfaces:** Produces `pub fn name_start(c: char) -> bool` และ `fn name_part(c: char) -> bool` ใน `parser.rs`

กฎสำคัญ:

```rust
fn name_part(c: char) -> bool {
    name_start(c) || unicode_ident::is_xid_continue(c)
}
```

- [ ] ใส่เทสต์: `git apply --include='tests/*' $P/01-thai-names.patch`
- [ ] ดูให้ตก: `cargo test --locked --test editor thai_names` → FAIL เพราะ `tai check` ไม่รับชื่อที่มีวรรณยุกต์
- [ ] ใส่โค้ด: `git apply --exclude='tests/*' $P/01-thai-names.patch`
- [ ] ดูให้ผ่าน: `cargo test --locked --test editor` → 5 passed

### Task 2: `else if`, `*=`, `/=`

**Files:** Modify `src/{parser,editor,fmt}.rs` • Test `tests/cli.rs`

**Interfaces:** Consumes `name_start` • Produces `Parser::conditional(&mut self) -> R<Stmt>`

`else if` คืน `Stmt::If(test, yes, vec![(line, Stmt::If(..))])` จึงไม่ต้องแก้ตัวรันหรือ Native แต่ละข้อต่อเรียก `enter()` เพื่อใช้ขีดจำกัด 64 ชั้นเดิม

- [ ] ใส่เทสต์: `git apply --include='tests/*' $P/02-else-if.patch`
- [ ] ดูให้ตก: `cargo test --locked --test cli else_if` → FAIL
- [ ] ใส่โค้ด: `git apply --exclude='tests/*' $P/02-else-if.patch`
- [ ] ดูให้ผ่าน: `cargo test --locked --test cli --test editor` → 20 และ 5 passed

### Task 3: `break` และ `continue`

**Files:** Modify `src/{parser,main,compiler,editor}.rs`, `tai.tmLanguage.json` • Test `tests/cli.rs`

**Interfaces:** Produces `Stmt::Break`, `Stmt::Continue` และชนิดคืนค่าใหม่ `Vm::{run,step,nested} -> R<Flow>`

```rust
enum Flow { Next, Return(Value), Break, Continue }
```

ลูปรับ `Break`/`Continue` ไว้เอง ฟังก์ชันรับ `Return` ตัวนับ `Parser::loops` ทำให้ใช้นอกลูปเป็น error ตั้งแต่อ่านโค้ด ต้องตรวจ `loops` ก่อน `pop()` ไม่เช่นนั้น error จะชี้บรรทัดถัดไป (พบตอนทำต้นแบบ) `fast.rs` และ `ir.rs` ไม่รับคำสั่งใหม่อยู่แล้ว จึงไม่ต้องแก้

- [ ] ใส่เทสต์: `git apply --include='tests/*' $P/03-break-continue.patch`
- [ ] ดูให้ตก: `cargo test --locked --test cli break_and` → FAIL
- [ ] ใส่โค้ด: `git apply --exclude='tests/*' $P/03-break-continue.patch`
- [ ] ดูให้ผ่าน: `cargo test --locked --test cli --test editor` → 21 และ 5 passed

### Task 4: คำสั่งตัวเลขและข้อความ

**Files:** Create `src/text.rs` • Modify `src/{main,compiler,editor}.rs` • Test `tests/cli.rs`

**Interfaces:** Produces
- `text::signature(name: &str) -> Option<(&'static [&'static str], &'static str)>`
- `text::misuse(name: &str, ty: &str) -> Option<String>`
- `text::call(name: &str, args: &[Value]) -> R<Value>`
- `Lower::new(program: &Block) -> Lower` ซึ่งจำชื่อฟังก์ชันทั้งไฟล์ใน `declared` ถ้าโปรแกรมประกาศ `round` ไว้ทีหลัง Native จะไม่แอบใช้คำสั่งในตัว

`fixed` ใช้ `format!` ของ Rust แล้วแก้เฉพาะค่ากึ่งกลางพอดีให้ปัดออกจากศูนย์ ลองกับเลขคณิตแม่นยำ 60,016 ค่าแล้วตรงทั้งหมด

- [ ] ใส่เทสต์: `git apply --include='tests/*' $P/04-numbers-text.patch`
- [ ] ดูให้ตก: `cargo test --locked --test cli numbers_and` → FAIL `unknown function`
- [ ] ใส่โค้ด: `git apply --exclude='tests/*' $P/04-numbers-text.patch`
- [ ] ดูให้ผ่าน: `cargo test --locked --test cli --test editor --test build` → 22, 5 และ 12 passed

### Task 5: ข้อความ error

**Files:** Modify `src/{parser,compiler}.rs` • Test `tests/editor.rs`

**Interfaces:** Produces `Parser::unclosed(&self) -> Option<(&'static str, usize)>` คืนวงเล็บปิดที่ขาดกับบรรทัดที่เปิด

รูปข้อความ: `expected ')', opened at line 1, found 'print'` และ `tai check` แสดงเฉพาะเลขบรรทัดชั้นในสุดเหมือน `tai run`

- [ ] ใส่เทสต์: `git apply --include='tests/*' $P/05-error-lines.patch`
- [ ] ดูให้ตก: `cargo test --locked --test editor errors_name` → FAIL
- [ ] ใส่โค้ด: `git apply --exclude='tests/*' $P/05-error-lines.patch`
- [ ] ดูให้ผ่าน: `cargo test --locked --test cli --test editor` → 22 และ 6 passed

### Task 6: ชุดโปรแกรมถูกและผิดในทุกโหมด

**Files:** Create `tests/cases.rs`, `tests/cases/{ok,bad,fixed}/`, `tests/cases/data.csv`, `scripts/check_fixed.py`, `benchmarks/syntax/compare.py`

**Interfaces:** Consumes งานที่ 1 ถึง 5 • Produces ชุดถดถอย ซึ่งบันทึกผลใหม่ด้วย `TAI_BLESS=1 cargo test --test cases` และต้องอ่านผลก่อนเก็บ

- [ ] ใส่ไฟล์: `git apply $P/06-cases.patch`
- [ ] รัน `cargo test --locked --test cases` → 3 passed (ประมาณ 25 วินาที เพราะ build Native 22 โปรแกรม)
- [ ] พิสูจน์ว่าชุดนี้จับข้อผิดพลาดได้: แก้ `3` เป็น `2` ใน `tests/cases/ok/integer.txt` รันซ้ำต้อง FAIL แล้วคืนค่าเดิม
- [ ] รัน `cargo build --locked && python3 scripts/check_fixed.py target/debug/tai` → `fixed() matches Python on 12000 values`

### Task 7: ตัวอย่าง คู่มือ และ LSP

**Files:** Create `examples/basics.tai`, `tests/golden/basics.txt` • Modify `README.md`, `START-TH.md`, `LANGUAGE-TH.md`, `tests/examples.rs`, `scripts/check_lsp.py`

- [ ] ใส่ไฟล์: `git apply $P/07-docs.patch`
- [ ] รัน `cargo test --locked --test examples basics` → 1 passed
- [ ] รัน `cargo build --locked && python3 scripts/check_lsp.py target/debug/tai` → พิมพ์ `LSP 100 edits median ...`
- [ ] รันโค้ดทุกบล็อกที่เพิ่มในคู่มือด้วย `tai run` ผลต้องตรงกับข้อความใต้บล็อก

### Task 8: ตรวจทั้งชุด Netra และรายงาน

**Files:** Modify `~/Documents/netra-tai/netra.tai` (นอก repo) • Create `docs/progress/0.2.1-easy-syntax.md`

- [ ] **ตรวจทั้งหมด**

```bash
cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked --no-fail-fast
```

Expected: ไม่มี warning และไม่มีเทสต์ตก

- [ ] **วัดความเร็ว** สร้าง binary ของ commit ฐานและของสาขาด้วย `cargo build --locked --release` บนเครื่องเดียวกัน คัดลอกเป็น `/tmp/tai-old` และ `/tmp/tai-new` แล้วรันขณะไม่มีงานหนักอื่น

```bash
python3 benchmarks/syntax/compare.py /tmp/tai-old /tmp/tai-new 15
```

Expected: ทุกแถวเปลี่ยนไม่เกิน +5% ต้นแบบได้ -3.6% ถึง +0.5% ด้านเวลา และไม่เกิน +2.9% ด้าน RAM

- [ ] **ลดโค้ด Netra** ใน `netra.tai` ลบฟังก์ชัน `whole` และ `fixed6` เปลี่ยน `whole(` เป็น `int(` และเปลี่ยนบรรทัดผลของ `label_line` เป็น

```tai
return join([str(id), fixed(xc, 6), fixed(yc, 6), fixed((x2 - x1) / width, 6), fixed((y2 - y1) / height, 6)], " ")
```

ใน `read_detections` เปลี่ยนส่วนหัวของลูปเป็นดังนี้ แล้วลบ `} else {` กับวงเล็บปิดของมัน และลดย่อหน้าส่วนที่เหลือหนึ่งชั้น

```tai
if header {
    header = false
    if join(row, ",") != "image,width,height,class,conf,x1,y1,x2,y2" { fail("หัวตาราง detections ไม่ถูกต้อง") }
    continue
}
```

- [ ] **ตรวจ Netra** `TAI=/tmp/tai-new python3 check.py <path ของ notebook>` → บรรทัดสุดท้าย `ผ่าน: ไม่มีรูปหรือวิดีโออยู่ทั้งใน train และ val`
- [ ] **เขียนรายงาน** `docs/progress/0.2.1-easy-syntax.md` บันทึก commit ฐาน ผลเทสต์ ตารางความเร็ว สิ่งที่ยังไม่ได้ทดสอบ และ CI ที่ยังรอ
- [ ] **หยุดรอเจ้าของ** ขอคำสั่ง commit, push และเลขรุ่น CI บน macOS, Linux และ Windows ตรวจได้ (ตั้งแต่ `731efd3` CI ใช้ macOS 26 แบบ Apple Silicon แทน Intel ซึ่งสเปกระบุไว้ ให้รายงานว่า Intel ยังไม่ได้ทดสอบ)หลัง push เท่านั้น จึงยังถือว่าไม่เสร็จก่อนขั้นนั้น

## สเปกกับงาน

| ข้อในสเปก | งาน |
|---|---|
| 1 ชื่อไทย | 1, 6, 7 |
| 2 `else if`, 4 `*=` `/=` | 2, 6 |
| 3 `break`/`continue` | 3, 6 |
| 5 ตัวเลข, 6 ข้อความและรายการ | 4, 6 |
| 7 ข้อความ error | 2, 3, 5, 6 |
| ความเร็ว, Netra, รายงาน | 8 |
