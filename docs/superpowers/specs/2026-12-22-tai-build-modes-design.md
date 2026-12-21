# Tai sub-project 2: `tai build` สองโหมด

วันที่ 2026-12-22 · ต่อจาก sub-project 1 (portable core, main 48d3eba)

## เป้าหมาย

`tai build FILE.tai` ต้องสร้างไฟล์รันได้ด้วยตัวเองบน macOS, Linux และ Windows **โดยไม่ต้องมี Rust** ในเครื่อง
และยังมีทางเลือก `--native` (เส้นทาง rustc เดิม) สำหรับคนที่ต้องการความเร็วสูงสุด

| โหมด | คำสั่ง | ต้องมี | ผลลัพธ์ |
|---|---|---|---|
| embed (ค่าเริ่มต้น) | `tai build app.tai` | แค่ `tai` | สำเนา runtime ของ `tai` + สคริปต์ที่ฝังไว้ |
| native | `tai build app.tai --native` | `rustc` | โปรแกรม Rust ที่คอมไพล์จาก Tai (ของเดิม) |

ทั้งสองโหมดต้องให้ผลลัพธ์ (stdout, exit code, ข้อความ error) เหมือน `tai run` สำหรับโปรแกรมที่ native รองรับ

## การออกแบบ

### Payload
- ตอน build: โหลดโปรแกรมด้วยลำดับเดียวกับ `modules::load` แล้วเก็บ **รายการไฟล์ต้นฉบับ** `(ชื่อแสดงผล, source)` ตามลำดับที่ expand
  (ไฟล์หลักอยู่ท้ายสุดหรือมี flag บอก) ชื่อแสดงผลเป็น path สัมพัทธ์กับไฟล์หลัก ไม่ใช่ path เต็มของเครื่องผู้สร้าง
- Payload format (เวอร์ชัน 1): magic `TAIPAYLOAD1`, จำนวนไฟล์, แต่ละไฟล์ = ความยาวชื่อ+ชื่อ UTF-8 + ความยาว source + source,
  ปิดท้ายด้วย SHA-256 ของทั้งหมด ตัวอ่านต้องตรวจขอบเขตทุกความยาว (ไม่ panic, ไม่จองหน่วยความจำตามตัวเลขที่ไม่ผ่านการตรวจ) และตรวจ hash
- ตอนรัน: parse ทีละไฟล์ ข้าม `import` แล้วต่อ block ตามลำดับ ได้ Block เดียวกับ `modules::load` (เลขบรรทัดของแต่ละไฟล์คงเดิม)
  ตรวจกฎเดิม: โมดูลรับเฉพาะ def/struct/import

### การฝังลงไฟล์รันได้
- ใช้ crate `libsui` (MIT, denoland/sui) ฝัง payload เป็น section ชื่อ `taiapp`
  ใน Mach-O / PE / ELF เพื่อให้ macOS ผ่าน `codesign --verify --strict` (ad-hoc sign ใหม่) และ Windows ยังเป็น PE ที่ถูกต้อง
  (ทดลองแล้ว: การต่อท้ายไฟล์ดิบบน macOS รันได้แต่ `codesign` ฟ้อง "main executable failed strict validation")
- Runtime ต้นแบบ = ไฟล์ `tai` ที่กำลังรันอยู่ (`std::env::current_exe`) ไม่ต้องดาวน์โหลดอะไร
- ตอนเริ่มโปรแกรม `main()` ตรวจ section `taiapp` ก่อนทำอย่างอื่น ถ้าเจอ: รัน payload โดยส่ง **argv ทั้งหมด** ให้สคริปต์
  (`args()` เห็นเหมือน `tai run app.tai ARGS...`) และไม่ตีความ argv เป็นคำสั่ง CLI ของ `tai` เลย
- ถ้าเจอ section แต่ payload เสีย → `error: embedded program is corrupt` exit 1

### CLI
- `tai build [FILE.tai] [--native] [--release] [--app] [-o PATH]`
- `--release` มีผลกับ native เท่านั้น (embed ใช้ runtime ที่ build มาแล้ว) — ใน embed ยอมรับแต่ไม่มีผล
- Windows: ถ้า `-o` ไม่มีนามสกุล ให้เติม `.exe` (ทั้งสองโหมด) และค่าเริ่มต้นคือ `app.exe`
- `--app` (macOS): ใช้ได้ทั้งสองโหมด; embed ใส่ไฟล์ที่ฝังแล้วเป็น `Contents/MacOS/TaiApp` แล้ว codesign bundle
- `--native` นอก macOS กับโปรแกรม SQLite/window ยังคง error เดิมจาก sub-project 1; embed รองรับทุกอย่างที่ `tai run` รองรับบนระบบนั้น
- Build cache ของโปรเจกต์ (`tai build` ในโฟลเดอร์โปรเจกต์) ต้องรวมโหมดและตัวตนของ runtime (hash ของ `current_exe`) ใน key
- กฎเดิมคงไว้: ไม่เขียนทับไฟล์ที่มีอยู่, staging ใน temp dir ข้าง ๆ แล้ว publish ทีเดียว, ไม่ตาม symlink

## ความปลอดภัย
- Payload เป็นข้อมูล ไม่ใช่โค้ดเครื่อง; ตัวอ่านต้องทนต่อไฟล์เสีย/ตัดท้าย/ความยาวเกินจริง (มี unit test แบบ fuzz-ish ตัด/สลับ byte)
- ไม่ฝัง path เต็มหรือข้อมูลเครื่องผู้สร้าง
- ไม่มีการโหลดไฟล์ข้างนอกตอนรันนอกจากที่สคริปต์เปิดเอง

## เกณฑ์เสร็จ
1. ตัวอย่างใน golden set ทุกตัว: build แบบ embed แล้วรันได้ผลตรงกับ golden (ทดสอบใน `tests/examples.rs`)
2. โปรแกรมที่ใช้ `import` ข้ามไฟล์ build แบบ embed แล้วรันจากโฟลเดอร์อื่นได้ (ไม่ต้องมีไฟล์ต้นฉบับ)
3. argv ส่งถึงสคริปต์ครบ รวมถึงค่าที่หน้าตาเหมือนคำสั่ง `tai` (`--version`, `build`)
4. macOS: ไฟล์ embed ผ่าน `codesign --verify --strict`; `--app` ทั้งสองโหมดผ่าน `scripts/check_ui.py`
5. `--native` ทำงานเหมือนเดิม (เทสต์เดิมผ่านหมด โดยเพิ่ม `--native` ที่จำเป็น)
6. Payload reader ทนข้อมูลเสีย (unit tests)
7. fmt / clippy `-D warnings` / `bash scripts/check_targets.sh` สะอาด; README + DEVELOP-TH อัปเดต (ภาษาไทย)

## นอกขอบเขต
- การดาวน์โหลด runtime ของ OS อื่น (cross-build) — ภายหลัง
- การบีบอัด/เข้ารหัส payload, Authenticode/notarization — sub-project 6
