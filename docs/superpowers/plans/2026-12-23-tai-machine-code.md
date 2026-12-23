# Tai สร้างโค้ดเครื่องเอง Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** ให้ `tai run` และโปรแกรมจาก `tai build` แปลงลูปตัวเลขและฟังก์ชัน Int ที่เรียกตัวเองเป็นคำสั่ง CPU ระหว่างรัน โดยผลลัพธ์และ error เหมือนเดิม

**Architecture:** `src/jit.rs` เป็นที่เดียวที่เรียก Cranelift และจัดการหน่วยความจำของโค้ด รับ `ir::Plan` และ `fast::Pure` ที่มีอยู่แล้วเป็นข้อมูลเข้า โค้ดเครื่องคืนเพียงสถานะสำเร็จหรือล้ม ถ้าล้มตัวรันเดิมทำใหม่เพื่อสร้าง error แต่ละคำสั่ง `for` จำ `Plan` ของตัวเองเพื่อให้ลูปซ้อนไม่ต้องเตรียมใหม่

**Tech Stack:** Rust 2024 (1.98 ขึ้นไป), Cranelift 0.139.1, `libc` บน Mac และ Linux, ฟังก์ชันระบบของ Windows

**สเปก:** `docs/superpowers/specs/2026-12-23-tai-machine-code-design.md`

**โค้ดของแต่ละงาน:** อยู่ใน `docs/superpowers/plans/2026-12-23-tai-machine-code/0N-*.patch` ครบทั้งโค้ดและเทสต์ ทำจาก `bb1fac5` ลองใส่ตามลำดับแล้วได้ไฟล์ตรงกับต้นแบบทุกไฟล์

## Global Constraints

- ไม่ commit, push, tag หรือออกรุ่นจนกว่าเจ้าของสั่งให้ทำขั้นนั้น และไม่เปลี่ยนเลขรุ่น
- ปลายทางต้องเป็น `34534-sys/Tai` เก็บ origin เดิม ห้าม `git add dist/ target/ .superpowers/`
- พื้นที่ว่างต่ำกว่า 700 MB ให้หยุด ใช้ `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0` และรัน cargo build ทีละตัว
- ลูป Int, Float64, ลูปซ้อนชั้นใน 100 รอบ และฟังก์ชันเรียกตัวเอง เร็วขึ้นอย่างน้อย 3 เท่า ลูปที่งานส่วนใหญ่เป็น `%` อย่างน้อย 2.5 เท่า
- โปรแกรมอื่นช้าลงไม่เกิน 5% และไฟล์ `tai` ไม่เกิน 5 MB ถ้าเกณฑ์ใดไม่ผ่านให้หยุดและรายงาน
- ผลลัพธ์ error และ exit code ตรงกันทั้ง `TAI_JIT=off`, ไม่ตั้ง และ `always`
- `tai build --native` และผลใน `tests/golden` เดิมไม่เปลี่ยน

## แผนที่ไฟล์

| ไฟล์ | หน้าที่ | งาน |
|---|---|---|
| `src/jit.rs` (ใหม่) | การตั้งค่า, ความร้อนของงาน, ที่จำลูป, สร้างโค้ด, หน่วยความจำ และ unit test 10 ข้อ | 1 |
| `src/ir.rs` | เปิดข้อมูลของ `Plan` ให้อ่าน เพิ่ม `key`, `fits`, `site` | 1 |
| `src/fast.rs` | `Pure` เก็บโค้ดของตัวเอง และ `read` ถูก inline เสมอ | 1 |
| `src/main.rs` | เรียก `fast_loop` และตรวจ `TAI_JIT` ก่อนเริ่ม | 1 |
| `Cargo.toml`, `Cargo.lock` | Cranelift เฉพาะ ARM และ x86 64 บิต และ `libc` | 1 |
| `tests/jit.rs` (ใหม่) | ทั้งโปรแกรม 4 ข้อ รวมโปรแกรม Mac ที่ลงนามแล้ว | 1 |
| `examples/machine_code.tai`, `tests/examples.rs`, `tests/golden/`, คู่มือสามไฟล์ | ตัวอย่างและเอกสาร | 2 |
| `docs/progress/machine-code.md` (ใหม่) | รายงาน | 3 |

## จุดที่ต่างจากสเปก

| สเปก | แผนนี้ | เหตุผล |
|---|---|---|
| ทุกระบบลองหน่วยความจำหนึ่งหน้าก่อน | Mac ใช้หน่วยความจำ `MAP_JIT` ที่ Tai จองเอง ระบบอื่นลองหนึ่งหน้าตามเดิม | ต้นแบบแรกถูกระบบฆ่า (exit 137) เมื่อลงนามแบบ hardened runtime ทั้งที่การลองหนึ่งหน้าผ่าน แบบใหม่ระบบจะปฏิเสธตั้งแต่ตอนจอง และ Tai ใช้ตัวรันเดิม |
| ลูปที่ทำงานก่อน `numeric_loop` ต้องส่งต่อให้ `Plan` | `Vm::fast_loop` ลองโค้ดเครื่องก่อน แล้วค่อยใช้ตัวรันเดิมสองตัว | จุดตัดสินใจอยู่ที่เดียว |
| ไม่ได้ระบุ | `read` ต้อง `#[inline(always)]` | การเพิ่มที่เรียกใช้ทำให้คอมไพเลอร์เลิก inline และทุกโปรแกรมช้าลงราว 10% |

## ขั้นเตรียม

- [x] ตรวจฐาน

```bash
cd ~/Documents/Tai-machine-code && git status --short && git log --oneline -1 && df -h .
export P=$PWD/docs/superpowers/plans/2026-12-23-tai-machine-code CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
git apply --check $P/01-machine-code.patch
```

Expected: `bb1fac5` มีเฉพาะสเปกและแผนเป็น untracked และ `git apply` ไม่มีข้อความ

---

### Task 1: โค้ดเครื่อง

**Files:** Create `src/jit.rs`, `tests/jit.rs` • Modify `src/{ir,fast,main}.rs`, `Cargo.toml`, `Cargo.lock`

**Interfaces:** Consumes `ir::Plan::build`, `fast::Pure::compile`, `Vm::integer_loop`, `Vm::numeric_loop` • Produces
- `Vm::fast_loop(&mut self, input: &Rc<str>, range: &Range<i64>, body: &Block) -> R<bool>` คืน `false` เมื่อยังไม่มีอะไรเปลี่ยน
- `Pure::run(&self, jit: &RefCell<jit::Jit>, x: i64, depth: usize) -> R<i64>`
- `jit::check() -> R<()>` แจ้ง `TAI_JIT` ที่พิมพ์ผิด

จุดที่ต้องอ่านละเอียด:

1. **อายุของโค้ด:** ตัวชี้ไปโค้ดเครื่องอยู่ใน `Vm` เดียวกับ `Engine` ที่เป็นเจ้าของหน่วยความจำ `Engine::drop` คืนหน่วยความจำ จึงห้ามส่งตัวชี้ออกนอก `Vm`
2. **การล้ม:** ลูปที่ล้มไม่เขียนตัวแปรกลับ ส่วนฟังก์ชันที่ล้มถูกตั้งเป็น `Never` ก่อนทำใหม่ ไม่เช่นนั้นทุกชั้นจะลองแล้วล้มซ้ำ
3. **ที่จำลูป:** `Site` ถือ `Rc<str>` ของชื่อตัวแปรลูปไว้ ที่อยู่จึงไม่ถูกใช้ซ้ำ และ `fits` ตรวจทั้งชนิด สิทธิ์แก้ไข และชื่อภายในที่อาจไปชนกับตัวแปรภายนอก
4. **การหาร:** ตรวจ 0 และ `ค่าต่ำสุด / -1` ก่อนคำสั่งหาร ข้ามการตรวจได้เมื่อตัวหารเป็นค่าคงที่อื่น
5. **Mac ARM:** `Writing` เปิดให้เขียนหน่วยความจำโค้ดเฉพาะช่วงแปลง และปิดเสมอเมื่อออกจากฟังก์ชันแม้แปลงไม่สำเร็จ

- [x] ใส่เทสต์: `git apply --include='tests/*' $P/01-machine-code.patch`
- [x] ดูให้ตก: `cargo test --locked --test jit` → `a_mistyped_setting_is_reported` FAILED ส่วนอีก 3 ข้อผ่าน เพราะตรวจว่าพฤติกรรมเดิมไม่เปลี่ยน
- [x] ใส่โค้ด: `git apply --exclude='tests/*' $P/01-machine-code.patch`
- [x] ดูให้ผ่าน: `cargo test --locked --test jit` → 4 passed และ `cargo test --locked --bin tai jit::` → 10 passed
- [x] `cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings` → ผ่าน
- [x] **จุดหยุด:** `cargo build --locked --release && stat -f %z target/release/tai` → ไม่เกิน 5,000,000

### Task 2: ตัวอย่างและคู่มือ

**Files:** Create `examples/machine_code.tai`, `tests/golden/machine_code.txt` • Modify `README.md`, `LANGUAGE-TH.md`, `DEVELOP-TH.md`, `tests/examples.rs`

- [x] ใส่ไฟล์: `git apply $P/02-docs.patch`
- [x] `cargo test --locked --test examples` → 26 passed
- [x] `./target/release/tai run examples/machine_code.tai` และแบบ `TAI_JIT=off` พิมพ์เหมือนกัน

### Task 3: ตรวจทั้งหมด วัด และรายงาน

**Files:** Create `docs/progress/machine-code.md`

- [x] `cargo test --locked --no-fail-fast` → 177 passed (เดิม 162 ใหม่ 15)
- [x] `TAI_JIT=always cargo test --locked --no-fail-fast` → 177 passed เก็บ log เต็มทั้งสองครั้ง
- [x] `bash scripts/check_targets.sh` → `Finished` ทั้ง Linux และ Windows
- [x] สร้าง release จาก `bb1fac5` แล้ววัดทุกงานในตารางล่าง สลับลำดับ อุ่น 3 รอบ วัดอย่างน้อย 11 รอบ งานสั้นอย่างน้อย 100 รอบ ผลลัพธ์ต้องตรงกันทุกรอบ
- [x] วัด RAM และเวลา release build เทียบกับฐาน
- [x] ลองลงนามแบบ hardened runtime ทั้งไม่มีสิทธิ์และมี `com.apple.security.cs.allow-jit` → ทำงานทั้งคู่ และแบบหลังเร็วกว่า
- [x] เขียนรายงาน รวมเกณฑ์ที่ไม่ผ่านถ้ามี และสิ่งที่ยังไม่ได้ทดสอบ
- [x] `git status --short` ต้องมีเฉพาะไฟล์ในแผนที่ไฟล์ สเปก และแผน
- [ ] **หยุดรอเจ้าของ** ขอคำสั่ง commit และ push

## ผลจากต้นแบบ

Mac Apple Silicon วันที่ 2026-12-23 เทียบกับ release ของ `bb1fac5` ต้องวัดซ้ำใน Task 3:

| งาน | เดิม ms | ใหม่ ms | ผล |
|---|---|---|---|
| Int บวก ลบ คูณ หาร 12 ล้านรอบ | 421.6 | 43.8 | 9.6 เท่า |
| Float64 8 ล้านรอบ | 439.4 | 51.1 | 8.6 เท่า |
| fibonacci(35) | 556.9 | 88.9 | 6.3 เท่า |
| ลูปซ้อน 120,000 × 100 | 283.0 | 80.2 | 3.5 เท่า |
| `%` สองคำสั่ง 12 ล้านรอบ | 423.1 | 141.2 | 3.0 เท่า |
| `%` คำสั่งเดียว 20 ล้านรอบ | 406.3 | 142.2 | 2.9 เท่า |
| `print(1)` | 3.71 | 3.79 | +2.1% |
| ลูปเล็ก 300 × 40 พร้อม print | 4.65 | 4.51 | -3.0% |
| `while` | 118.3 | 118.0 | -0.3% |
| เรียกฟังก์ชันสองพารามิเตอร์ | 63.3 | 61.8 | -2.3% |
| Array และ `for x in` | 37.1 | 36.8 | -0.8% |

- ลูปซ้อนใช้งานเดิม 283 ms ซึ่งต่ำกว่า 300 ms ในสเปกเล็กน้อย Task 3 ให้เพิ่มจำนวนรอบ
- ขนาดไฟล์ 1,784,896 → 3,175,856 ไบต์ โปรแกรมจาก `tai build` ปกติใหญ่ขึ้นเท่ากัน
- RAM สูงสุดของ `print(1)` 2.4 → 2.5 MB และเมื่อใช้โค้ดเครื่อง 2.4 → 3.8 MB
- เทสต์ 177 ข้อผ่านทั้งแบบปกติและ `always` รวมโปรแกรมสุ่มราว 4,000 แบบที่เทียบ Float64 ทีละบิต

## เรื่องที่ต้องรู้ก่อนรวมสาขา

- รวมกับ `feat/compare` จะชนกันที่ `Cargo.toml` และ `Cargo.lock` เพราะทั้งคู่เพิ่ม `libc` ให้เก็บส่วน `libc` ไว้ที่เดียว แล้วรัน `cargo check` เพื่อปรับ lock
- ชุดตัวติดตั้งบน Mac ต้องลงนามพร้อมสิทธิ์ `com.apple.security.cs.allow-jit`
- ยังไม่ได้รันโค้ดเครื่องบน x86 จริง Linux และ Windows ใน CI จะเป็นครั้งแรก จึงห้ามนับว่าผ่านจนกว่า CI จะผ่าน
