# Tai ชุดที่ 2 "ไฟล์และการเรียกโปรแกรมอื่น" Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** ให้ Tai จัดไฟล์และเรียกโปรแกรมอื่นได้เองโดยไม่ทับข้อมูลเดิม และให้ Netra เหลือ Python เฉพาะวิดีโอ ตรวจจับ และเทรน

**Architecture:** คำสั่งไฟล์อยู่ใน `src/files.rs` และการเรียกโปรแกรมอยู่ใน `src/process.rs` ทั้งสองไฟล์ใช้ร่วมกันทุกโหมด ตัวรันเรียกโดยตรง ส่วน Native ใส่ซอร์สเข้าไปเฉพาะเมื่อโปรแกรมใช้ แบบเดียวกับ `src/text.rs`

**Tech Stack:** Rust 2024 และไลบรารีมาตรฐานเท่านั้น, Python 3 สำหรับ Netra และสคริปต์ตรวจ

**สเปก:** `docs/superpowers/specs/2026-12-22-tai-files-processes-design.md`

**โค้ดของแต่ละงาน:** อยู่ใน `docs/superpowers/plans/2026-12-22-tai-files-processes/0N-*.patch` ครบทั้งโค้ดและเทสต์ ทำจาก `7017fe8` และต้องใช้ตามลำดับ ลองใส่ทีละไฟล์จาก commit นี้แล้ว Clippy และเทสต์ที่เกี่ยวข้องผ่านทุกขั้นบน Mac Apple Silicon

## Global Constraints

- ไม่ commit, push, tag, เผยแพร่ หรือออกรุ่นจนกว่าเจ้าของสั่งให้ทำขั้นนั้น และไม่เปลี่ยนเลขรุ่นเอง (เสนอ 0.2.2)
- เก็บ origin เดิม ปลายทางต้องเป็น `34534-sys/Tai` ห้าม `git add dist/ target/ .superpowers/`
- พื้นที่ว่างต่ำกว่า 700 MB ให้หยุด ใช้ `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0` และรัน cargo build ทีละตัว
- `copy_file` และ `move_file` ห้ามแทนของเดิม มีเพียง `overwrite_text` ที่แทนได้ และไม่มีคำสั่งลบ
- เมื่อคำสั่งคืน error ต้องไม่มีไฟล์ชั่วคราวหรือตัวจองชื่อเหลือ
- `run` และ `run_live` ไม่ผ่าน shell
- ฟังก์ชันของผู้ใช้ที่ชื่อเดียวกับคำสั่งใหม่ต้องชนะในทุกโหมด
- ไม่เพิ่ม dependency ไม่เปลี่ยนรหัส error เดิม และผลใน `tests/golden` เดิมต้องไม่เปลี่ยน
- ความเร็วหรือ RAM แย่ลงเกิน 5% ต้องวัดซ้ำและอธิบาย

## แผนที่ไฟล์

| ไฟล์ | หน้าที่ | งาน |
|---|---|---|
| `src/files.rs` (ใหม่) | รายชื่อ, ส่วนของ path, สร้าง คัดลอก ย้าย เขียนแทน | 1 |
| `src/process.rs` (ใหม่) | `run`, `run_live` | 2 |
| `src/main.rs`, `src/compiler.rs` | เรียกสองไฟล์ข้างบน และใส่ใน Native เมื่อใช้ | 1, 2 |
| `src/editor.rs` | completion, hover, `T401`, `T402` | 1, 2 |
| `tests/cases.rs`, `tests/cases/` | โปรแกรมถูก 12 ในทุกโหมด และผิด 17 ใน `run` โดยแต่ละรอบได้โฟลเดอร์ว่างของตัวเองที่ `args()[0]` | 1, 2 |
| `tests/files.rs` (ใหม่) | แย่งชื่อ, สิทธิ์, ลิงก์, ชื่อแปลก, 10,000 ไฟล์, โปรแกรมลูก | 1, 2, 3 |
| `examples/organize.tai` (ใหม่), คู่มือ | ตัวอย่างและเอกสาร | 3 |
| `~/Documents/netra-tai/` (นอก repo) | ย้ายงานไฟล์มาที่ Tai | 4 |

## จุดที่ต่างจากสเปก

| สเปก | แผนนี้ | เหตุผล |
|---|---|---|
| Windows ใช้ rename ปกติกับโฟลเดอร์ | เรียก `MoveFileExW` โดยไม่เปิดตัวเลือกแทนของเดิม ทั้งไฟล์และโฟลเดอร์ | เอกสารของ Rust ไม่รับประกันว่า rename จะไม่แทนของเดิมบน Windows |
| ไฟล์ชั่วคราวในโฟลเดอร์ปลายทาง | โฟลเดอร์ชั่วคราว `.tai-…` ที่มีไฟล์อยู่ข้างใน | สร้างได้เฉพาะเมื่อยังไม่มีชื่อนั้น จึงไม่เขียนทับไฟล์ของคนอื่น |
| `T402` เมื่อเปิดโปรแกรมไม่ได้ | รวมกรณีผลเกิน 64 MB | เป็น error จากโปรแกรมภายนอกเหมือนกัน |
| ไม่ได้ระบุ | path ว่างเป็น error และย้ายโฟลเดอร์เข้าตัวเองได้ข้อความเฉพาะ | ไลบรารีของ Rust ถือว่าสร้างโฟลเดอร์ชื่อว่างสำเร็จ |
| ไม่ได้ระบุ | `overwrite_text` เขียนผ่านลิงก์ เก็บสิทธิ์เดิม และไม่แทนไฟล์อ่านอย่างเดียว | ไม่ให้คำสั่งแทนลิงก์หรือข้ามการป้องกันของผู้ใช้ |
| Netra ไม่ได้ระบุ | เฟรมวิดีโอลงโฟลเดอร์ `_part` ก่อนแล้วค่อยเปลี่ยนชื่อ | ถ้าหยุดกลางทาง รอบต่อไปจะไม่เข้าใจว่าแตกครบแล้ว |

## ขั้นเตรียม

- [ ] **ตรวจฐาน**

```bash
cd ~/Documents/Tai-easy-syntax && git status --short && git log --oneline -1 && git remote -v && df -h .
```

Expected: `7017fe8` หรือ commit ที่รวม 0.2.1 แล้ว มีเฉพาะเอกสารชุดที่ 2 เป็น untracked

- [ ] **สร้าง worktree** ด้วย skill superpowers:using-git-worktrees สาขา `feat/files-processes` จาก commit ข้างบน แล้วตั้งค่า

```bash
export P=$HOME/Documents/Tai-files/docs/superpowers/plans/2026-12-22-tai-files-processes CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
git apply --check $P/01-files.patch
```

Expected: ไม่มีข้อความ ถ้าไม่ผ่านแปลว่าฐานเปลี่ยน ให้หยุดและทำ patch ใหม่จากฐานนั้น

ทุกงานใส่เทสต์ก่อน ดูให้ตก ใส่โค้ด แล้วดูให้ผ่าน อ่าน patch ก่อนใช้ทุกครั้ง การ commit รอคำสั่งเจ้าของ

---

### Task 1: คำสั่งไฟล์

**Files:** Create `src/files.rs`, `tests/files.rs` • Modify `src/{main,compiler,editor}.rs`, `tests/cases.rs` • Test `tests/cases/{ok,bad,fixed}/`

**Interfaces:** Consumes `declared` และ `uses_*` ใน `Lower` • Produces
- `files::signature(name: &str) -> Option<(&'static [&'static str], &'static str)>`
- `files::call(name: &str, args: &[Value]) -> R<Value>`
- `outside(error: &str) -> Option<(&'static str, &'static str, usize)>` ใน `editor.rs` คืนรหัส คำแนะนำ และตำแหน่งที่ชื่อคำสั่งเริ่ม

ส่วนที่ต้องอ่านให้ละเอียดคือการย้ายโดยไม่ทับ บน macOS และ Linux `rename` ทับไฟล์เงียบ ๆ จึงต้องจองชื่อก่อน:

```rust
if folder { fs::create_dir(to)? } else { fs::File::create_new(to)?; }
fs::rename(from, to).inspect_err(|_| {
    if folder {
        let _ = fs::remove_dir(to);
    } else if fs::symlink_metadata(to).is_ok_and(|m| m.is_file() && m.len() == 0) {
        let _ = fs::remove_file(to);
    }
})
```

`remove_dir` ลบได้เฉพาะโฟลเดอร์ว่าง และไฟล์จะถูกลบเมื่อยาว 0 ไบต์เท่านั้น จึงไม่ลบข้อมูลที่โปรแกรมอื่นเพิ่งเขียน

- [ ] ใส่เทสต์: `git apply --include='tests/*' $P/01-files.patch`
- [ ] ดูให้ตก: `cargo test --locked --test files` → FAIL `unknown function`
- [ ] ใส่โค้ด: `git apply --exclude='tests/*' $P/01-files.patch`
- [ ] ดูให้ผ่าน: `cargo test --locked --test files --test cases --test editor` → 5, 3 และ 6 passed
- [ ] ตรวจว่าเทสต์ไม่เปลี่ยนไฟล์ใน repo: `git status --short tests/cases` ต้องมีเฉพาะไฟล์จาก patch

### Task 2: เรียกโปรแกรมอื่น

**Files:** Create `src/process.rs` • Modify `src/{main,compiler,editor}.rs` • Test `tests/files.rs`, `tests/cases/`

**Interfaces:** Consumes `outside` จาก Task 1 • Produces `process::signature` และ `process::call` รูปเดียวกับ `files`

`capture` อ่าน stdout และ stderr คนละ thread พร้อมกัน ถ้าอ่านทีละช่อง โปรแกรมลูกจะค้างเมื่ออีกช่องเต็ม

- [ ] ใส่เทสต์: `git apply --include='tests/*' $P/02-process.patch`
- [ ] ดูให้ตก: `cargo test --locked --test files` → 2 failed `unknown function 'run'`
- [ ] ใส่โค้ด: `git apply --exclude='tests/*' $P/02-process.patch`
- [ ] ดูให้ผ่าน: `cargo test --locked --test files --test cases --test editor` → 7, 3 และ 6 passed

### Task 3: ตัวอย่างและคู่มือ

**Files:** Create `examples/organize.tai` • Modify `LANGUAGE-TH.md`, `README.md`, `DEVELOP-TH.md` • Test `tests/files.rs`

- [ ] ใส่ไฟล์: `git apply $P/03-docs.patch`
- [ ] รัน `cargo test --locked --test files organize` → 1 passed
- [ ] รันโค้ดสองบล็อกใหม่ใน `LANGUAGE-TH.md` ในโฟลเดอร์ชั่วคราวที่มี `รูป/a.jpg` และ `รูป/c.txt` → ใน `ผลลัพธ์` มีเฉพาะ `a.jpg` และบล็อกที่สองพิมพ์รุ่นของ Python
- [ ] รัน `cargo build --locked && python3 scripts/check_lsp.py target/debug/tai` → พิมพ์ `LSP 100 edits median ...`

### Task 4: Netra

**Files:** Create `~/Documents/netra-tai/tai-0.2.2/` จากสำเนาของ `tai-0.2.1/` (ไม่แก้โฟลเดอร์เดิม เพราะรุ่นที่ปล่อยแล้วรันโค้ดใหม่ไม่ได้) • Modify `~/Documents/netra-tai/README.md`

**Interfaces:** Consumes ทุกคำสั่งจาก Task 1 และ 2 • Produces `tai run main.tai round1 FOLDER`, `coco FOLDER ROUND`, `round ROUND` พร้อม `--dir` และ `--python`

`netra.py` ลดจาก 206 เหลือ 69 บรรทัด มีเฉพาะ `frames`, `detect`, `train` ไฟล์ `check_rounds.py` จำลองรอบ 1 ถึง 3 ด้วย YOLO และ OpenCV ปลอม

- [ ] คัดลอกและใส่ patch

```bash
cargo build --locked --release && export TAI=$PWD/target/release/tai
cd ~/Documents/netra-tai && test ! -e tai-0.2.2 && cp -R tai-0.2.1 tai-0.2.2 && cd tai-0.2.2 && patch -p1 < $P/04-netra.patch
```

- [ ] `python3 check_rounds.py` → `ผ่าน: รอบ 1 ถึง 3, COCO ไม่ซ้ำ, รันซ้ำไม่ลบของเดิม และหยุดเมื่อ Python ล้ม`
- [ ] `python3 check.py <path ของ notebook>` → บรรทัดสุดท้าย `ผ่าน: ไม่มีรูปหรือวิดีโออยู่ทั้งใน train และ val`
- [ ] ใน `README.md` เพิ่มหัวข้อสำหรับ 0.2.2 ใต้ส่วนวิธีใช้เดิม

````markdown
## ใช้กับ Tai 0.2.2

โค้ดอยู่ใน `tai-0.2.2/` เรียกจาก Tai โดยตรง และ `netra.py` เหลือเฉพาะงาน YOLO กับวิดีโอ

```sh
cd tai-0.2.2
tai run main.tai round1 Netra-edge-dataset-3
tai run main.tai coco /content/coco 2
tai run main.tai round 2
```

- ข้อมูลอยู่ใน `Project_Pseudo` ของโฟลเดอร์ที่รัน ใช้ `--dir FOLDER` เพื่อเลือกที่อื่น และ `--python PATH` เพื่อเลือก Python
- ผลเก่าถูกย้ายไปชื่อที่ลงท้าย `_old_1`, `_old_2` ไม่ถูกลบ ควรตรวจพื้นที่และลบเองเมื่อไม่ใช้
- ตัวสุ่มต่างจาก Python รูป COCO จึงเป็นคนละชุดกับรุ่นก่อน อย่าใช้สองรุ่นปนกันในโปรเจกต์เดียว
- ไฟล์ COCO ขนาด 421 MB ที่สร้างจำลองใช้ RAM ประมาณ 1.5 GB
````

- [ ] ถ้ามีไฟล์ COCO จริงและโมเดล YOLO ให้รันรอบ 1 และ 2 จริง ถ้าไม่มีให้บันทึกว่ายังไม่ได้ทดสอบกับ YOLO จริง

### Task 5: ตรวจทั้งชุดและรายงาน

**Files:** Create `docs/progress/0.2.2-files-processes.md`

- [ ] **ตรวจทั้งหมด**

```bash
cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked --no-fail-fast
bash scripts/check_targets.sh
```

Expected: ไม่มีเทสต์ตก ไม่มี warning และทั้ง Linux กับ Windows จบด้วย `Finished`

- [ ] **วัดความเร็ว** สร้าง release binary ของ `7017fe8` และของสาขาด้วย toolchain เดียวกัน แล้วรันขณะไม่มีงานหนักอื่น

```bash
python3 benchmarks/syntax/compare.py /tmp/tai-old /tmp/tai-new 11
```

Expected: ไม่เกิน +5% ต้นแบบได้ -1.3% ถึง +3.2% ยกเว้น `fibonacci` +5.6% ซึ่งใช้เวลาเพียง 3 ms เมื่อวัดซ้ำ 400 รอบได้ 2.970 และ 2.968 ms จึงไม่ช้าลง RAM เพิ่มไม่เกิน 2.8%

- [ ] **เขียนรายงาน** บันทึก commit ฐาน ผลเทสต์ ตารางความเร็ว ผล Netra และสิ่งที่ยังไม่ได้ทดสอบ
- [ ] **หยุดรอเจ้าของ** ขอคำสั่ง commit, push และเลขรุ่น ถือว่าเสร็จเมื่อ CI ผ่านครบสามระบบเท่านั้น

## สิ่งที่ต้นแบบยังพิสูจน์ไม่ได้

- **Windows:** ตรวจได้เพียงว่าคอมไพล์ผ่าน การย้ายด้วย `MoveFileExW`, การแย่งชื่อ และ path ยาว ต้องดูผลจริงใน CI
- **ข้ามดิสก์:** ข้อความ `on another disk` ยังไม่มีเทสต์ เพราะต้องมีดิสก์ที่สอง ลองด้วยมือได้เมื่อมีดิสก์ภายนอก
- **YOLO และวิดีโอจริง:** จำลองทั้งหมด
- **ไฟดับกลางคำสั่ง:** ไม่ได้ทดสอบ
- **macOS บน CI:** 0.2.1 ผ่าน Linux และ Windows แต่ macOS 26 ถูกยกเลิกอีกครั้งใน run 51091532412

## สเปกกับงาน

| ข้อในสเปก | งาน |
|---|---|
| 1 ดูไฟล์, 2 ส่วนของ path, 3 สร้างและเปลี่ยน | 1 |
| 4 เรียกโปรแกรมอื่น | 2 |
| 5 ข้อความ error, ความเข้ากันได้ | 1, 2 |
| ความปลอดภัย (คำเตือนในคู่มือ), ตัวอย่าง | 3 |
| Netra | 4 |
| ความเร็ว, รายงาน, CI | 5 |
