# tai compare Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** เพิ่ม `tai compare` ที่รัน pipeline หลายไฟล์ วัดเวลา RAM, CPU และคะแนน แล้วบอกว่าตัวไหนควรใช้

**Architecture:** `src/measure.rs` เริ่ม process หนึ่งตัวและคืนตัวเลข เป็นที่เดียวที่ต่างกันตามระบบ `src/compare.rs` อ่านตัวเลือก รันสลับลำดับ เลือก และพิมพ์ตาราง ฟังก์ชันเลือกรับตัวเลขอย่างเดียวจึงทดสอบได้โดยไม่จับเวลา

**Tech Stack:** Rust 2024, `libc` บน Mac และ Linux, ฟังก์ชันระบบของ Windows

**สเปก:** `docs/superpowers/specs/2026-12-23-tai-compare-design.md`

**โค้ดของแต่ละงาน:** อยู่ใน `docs/superpowers/plans/2026-12-23-tai-compare/0N-*.patch` ครบทั้งโค้ดและเทสต์ ทำจาก `bb1fac5` และต้องใช้ตามลำดับ ลองใส่จาก commit นี้แล้วได้ไฟล์ตรงกับต้นแบบทุกไฟล์

## Global Constraints

- ไม่ commit, push, tag หรือออกรุ่นจนกว่าเจ้าของสั่งให้ทำขั้นนั้น และไม่เปลี่ยนเลขรุ่น
- ปลายทางต้องเป็น `34534-sys/Tai` เก็บ origin เดิม ห้าม `git add dist/ target/ .superpowers/`
- พื้นที่ว่างต่ำกว่า 700 MB ให้หยุด ใช้ `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0` และรัน cargo build ทีละตัว
- ไม่เปลี่ยนไวยากรณ์, `tai bench` หรือผลใน `tests/golden`
- dependency ใหม่มีเพียง `libc` ซึ่งอยู่ใน `Cargo.lock` แล้ว
- เทสต์ต้องไม่ตัดสินจากความเร็วจริงของเครื่อง
- `tai run` เปิดช้าลงไม่เกิน 5% ถ้าเกินต้องวัดซ้ำและอธิบาย

## แผนที่ไฟล์

| ไฟล์ | หน้าที่ | งาน |
|---|---|---|
| `src/measure.rs` (ใหม่) | เวลา, CPU, RAM และ exit status ของ process | 1 |
| `src/compare.rs` (ใหม่) | ตัวเลือก คะแนน การเลือก และตาราง พร้อม unit test 9 ข้อ | 1 |
| `src/compiler.rs` | แยก `calls(block, names)` จาก `uses_window` เพื่อใช้ร่วมกัน | 1 |
| `src/main.rs`, `Cargo.toml`, `Cargo.lock` | คำสั่ง ข้อความช่วยเหลือ และ `libc` | 1 |
| `tests/compare.rs` (ใหม่) | รันคำสั่งจริง 7 ข้อ | 1, 2 |
| `examples/compare/` (ใหม่), `README.md`, `START-TH.md` | ตัวอย่างและคู่มือ | 2 |
| `docs/progress/tai-compare.md` (ใหม่) | รายงาน | 3 |

## จุดที่ต่างจากสเปก

| สเปก | แผนนี้ | เหตุผล |
|---|---|---|
| ใช้ `best` เมื่อเร็วสุดและใช้ RAM น้อยสุดเป็นตัวเดียวกัน | ใช้ `best` เมื่อเหลือตัวเดียวเท่านั้น นอกนั้นแสดง `fastest, least memory` | ตัวที่เหลืออาจได้คะแนนสูงกว่า การเรียกว่า best จะทำให้เข้าใจผิด |
| มีป้าย `fastest` และ `least memory` | เพิ่ม `highest score`, `least cpu` และ `in between` | ตัวที่ไม่ถูกตัดต้องมีเหตุผลแสดง |
| เตือนเมื่อเวลาแกว่งเกิน 10% | และต้องแกว่งอย่างน้อย 5 ms | โปรแกรมไม่กี่มิลลิวินาทีแกว่งเกิน 10% เป็นปกติ และใช้เกณฑ์ 5 ms เดียวกับการนับว่าเท่ากัน |
| ไม่ได้ระบุเวลาตรวจคะแนนที่ปนกัน | ตรวจหลังรอบอุ่นเครื่องและทุกรอบ | ไม่ต้องรอจนรันครบ |

## ขั้นเตรียม

- [ ] ตรวจฐาน

```bash
cd ~/Documents/Tai-compare && git status --short && git log --oneline -1 && df -h .
export P=$PWD/docs/superpowers/plans/2026-12-23-tai-compare CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
git apply --check $P/01-compare.patch
```

Expected: `bb1fac5` มีเฉพาะสเปกและแผนเป็น untracked และ `git apply` ไม่มีข้อความ ถ้าไม่ผ่านแปลว่าฐานเปลี่ยน ให้หยุดและทำ patch ใหม่

---

### Task 1: คำสั่ง compare

**Files:** Create `src/measure.rs`, `src/compare.rs` • Modify `src/main.rs`, `src/compiler.rs`, `Cargo.toml`, `Cargo.lock` • Test `tests/compare.rs`

**Interfaces:** Consumes `modules::load`, `editor::explain` • Produces
- `measure::run(&mut Command, out, err) -> io::Result<Finished<A, B>>` โดย `out` และ `err` อ่าน pipe คนละ thread
- `compiler::calls(block: &Block, names: &[&str]) -> bool`
- `compare::command(args: &[String]) -> R<()>`

จุดที่ต้องอ่านละเอียด:

1. `finish` บน Mac และ Linux เรียก `wait4` แทน `Child::wait` ห้ามรอ process เดิมซ้ำ เพราะระบบอาจนำหมายเลขไปใช้ใหม่แล้ว
2. `ru_maxrss` บน Mac เป็นไบต์ แต่บน Linux เป็น KB
3. `choose` เทียบกับตัวที่ยังเหลือเท่านั้น จึงมีอย่างน้อยหนึ่งตัวเหลือเสมอ แม้ความต่างในช่วง 5% จะวนเป็นวงกลม
4. `read_score` เก็บครั้งละไม่เกิน 1,024 ไบต์ต่อบรรทัด บรรทัดคะแนนที่ยาวเกินถือว่าผิด ไม่ตัดแล้วอ่านเป็นเลขอื่น

- [ ] ใส่เทสต์: `git apply --include='tests/*' $P/01-compare.patch`
- [ ] ดูให้ตก: `cargo test --locked --test compare` → 0 passed, 6 failed
- [ ] ใส่โค้ด: `git apply --exclude='tests/*' $P/01-compare.patch`
- [ ] ดูให้ผ่าน: `cargo test --locked --test compare` → 6 passed และ `cargo test --locked --bin tai compare::` → 9 passed
- [ ] `cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings` → ผ่าน

### Task 2: ตัวอย่างและคู่มือ

**Files:** Create `examples/compare/small.tai`, `examples/compare/large.tai` • Modify `README.md`, `START-TH.md` • Test `tests/compare.rs`

**Interfaces:** Consumes `tai compare` จาก Task 1

- [ ] ใส่ไฟล์: `git apply $P/02-docs.patch`
- [ ] `cargo test --locked --test compare` → 7 passed
- [ ] รันคำสั่งใน README ตรงตัว:

```bash
cargo build --locked && ./target/debug/tai compare examples/compare/small.tai examples/compare/large.tai --min-score 0.8 -- examples/points.csv
```

Expected: exit 0 ทั้งสองไฟล์มีคะแนนและไม่มี `below`

### Task 3: ตรวจทั้งหมดและรายงาน

**Files:** Create `docs/progress/tai-compare.md`

- [ ] `cargo test --locked --no-fail-fast` เก็บ log เต็ม → 178 passed, 0 failed (เดิม 162 ใหม่ 16)
- [ ] `bash scripts/check_targets.sh` → จบด้วย `Finished` ทั้ง Linux และ Windows
- [ ] สร้าง release จาก `bb1fac5` และจากงานนี้ วัด `tai run` ของ `print(1)` สลับลำดับ อุ่น 10 รอบ วัด 120 รอบ บันทึกค่ากลาง p95 และขนาดไฟล์
- [ ] ลองกับงานที่รู้คำตอบด้วยไฟล์ release: โปรแกรมจอง 200 MB ต้องได้ RAM มากกว่าโปรแกรมเปล่าราว 200 MB และโปรแกรมหลายแกนต้องมี cpu มากกว่า time
- [ ] เขียนรายงาน: ตัวเลขข้างต้น จุดที่ต่างจากสเปก และรายการที่ยังไม่ได้ทดสอบ
- [ ] `git status --short` ต้องมีเฉพาะไฟล์ในแผนที่ไฟล์ สเปก และแผน
- [ ] **หยุดรอเจ้าของ** ขอคำสั่ง commit และ push แยกจากการลงมือทำ

## ผลจากต้นแบบ

วัดบน Mac Apple Silicon วันที่ 2026-12-23 ต้องวัดซ้ำใน Task 3:

| เรื่อง | ผล |
|---|---|
| เทสต์ทั้งหมด | 178 passed, 0 failed |
| ตรวจคอมไพล์ Linux และ Windows | ผ่าน แต่ไม่ได้รันจริง |
| เวลาเปิดโปรแกรม 120 รอบ | 3.76 → 3.76 ms (+0.1%), p95 3.96 → 4.05 ms |
| ขนาด release | 1,784,896 → 1,834,576 ไบต์ (+2.8%) |

## ยังไม่รู้จนกว่าจะรัน CI

- ตัวเลข RAM และ CPU บน Windows โค้ดอ่านหลัง process จบโดยถือ handle ไว้ เทสต์ `memory_is_measured_in_the_right_unit` จะบอกว่าถูกหรือไม่
- หน่วย RAM บน Linux ใช้เทสต์เดียวกัน
- Mac Intel ขึ้นกับว่า GitHub มีเครื่องให้ CI หรือไม่
