# Tai Core 0.2.1

เริ่มจาก [คู่มือติดตั้งและเขียนแอปแรก](START-TH.md) บน Mac Apple Silicon รันไฟล์ได้ด้วย `tai main.tai` หรือ `tai run main.tai` ดู [ไวยากรณ์และวิธีแก้ข้อผิดพลาด](LANGUAGE-TH.md) ของรุ่น 0.2.1

ตั้งแต่ 0.0.8 ภาษาใช้ชื่อ **Tai** ชื่อคำสั่งคือ `tai` และใช้ไฟล์ `.tai` สำหรับโค้ดใหม่ ชุดทดลองนี้รองรับไฟล์ `.nora` จากรุ่นก่อนด้วย หากมีโมดูลชื่อเดียวกัน ระบบจะเลือกนามสกุลเดียวกับไฟล์ที่ import ก่อน ส่วนรายงานการทดสอบเก่ายังคงชื่อที่ใช้ในวันที่วัดผล

เปิด Terminal ในโฟลเดอร์นี้ แก้ main.tai แล้วบันทึกเป็น UTF-8

```sh
tai run main.tai
tai run examples/fibonacci.tai
tai repl
```

REPL รับทีละบรรทัด ใช้ ; คั่นหลายคำสั่งในบรรทัดเดียว ออกจาก REPL ด้วย :quit หรือ Ctrl+D

```tai
fn square(x: Int) -> Int { return x * x }
var total = 0
for i in 1..4 {
    total += square(i)
}
print(total) // 14
```

- x = 1 สร้างตัวแปรคงค่า ใช้ var x = 1 ถ้าต้องการเปลี่ยนค่าด้วย =, +=, -=, *= หรือ /=
- รองรับ Int แบบ signed 64 บิต, Bool, String, Array และ Unit ตรวจชนิดขณะรัน การหารจำนวนเต็มตัดเศษเข้าหาศูนย์
- ใช้ `else if` ต่อเงื่อนไข ใช้ `break` ออกจากลูปและ `continue` ข้ามไปรอบถัดไป ตั้งชื่อภาษาไทยได้รวมวรรณยุกต์ ดู examples/basics.tai
- ใช้ + ต่อข้อความ ใช้ len(items) นับสมาชิก และ items[0] อ่านตัวแรก ข้อความนับตาม Unicode scalar
- เงื่อนไข if ต้องเป็น Bool ช่วง a..b ไม่รวม b
- ประกาศ fn และ struct ไว้ตรงไหนของไฟล์ก็ได้ เรียกจากบรรทัดที่อยู่เหนือกว่าได้ ระบุชนิดพารามิเตอร์เมื่อระบบอนุมานไม่ได้ ฟังก์ชันเห็นเฉพาะตัวแปรในตัวเองและพารามิเตอร์ เรียกซ้อนได้ลึกสุด 128 ชั้น
- รุ่นทดลองนี้ใช้กับโค้ดที่ไว้ใจได้ รองรับการฝึกโมเดลเบื้องต้น ยังไม่มี Web/UI ครบชุด

## สร้างโปรแกรมด้วย Tai รุ่นพัฒนา

ตรวจด้วย `tai --help` ว่ามีตัวเลือก `--native` หากใช้ ZIP บน Mac ให้เปิด Terminal ในโฟลเดอร์ที่แตกแล้วและใช้ `./tai` แทน `tai`

| คำสั่ง | เหมาะกับงาน |
|---|---|
| `tai run main.tai` | แก้แล้วรันจากไฟล์โดยตรง |
| `tai build main.tai -o demo` | ฝังตัวรันและซอร์ส Tai รวมโมดูลที่นำเข้า สร้างได้แม้ไม่มี Rust |
| `tai build main.tai --native --release -o fast` | แปลงเป็น Rust แล้วคอมไพล์แบบปรับประสิทธิภาพ ต้องมี rustc และตัวลิงก์ตอนสร้าง |

เรียก `./demo` บน macOS หรือ Linux และ `.\demo.exe` ใน PowerShell บน Windows ทั้งสองวิธีสร้างไฟล์สำหรับระบบและสถาปัตยกรรมเดียวกับเครื่องที่ใช้สร้าง ไฟล์ข้อมูลเช่น CSV และ SQLite ให้จัดส่งแยกต่างหาก การฝังไม่ได้ซ่อนซอร์สโค้ด อย่าใส่ข้อมูลลับในโปรแกรม

สำหรับโปรเจกต์ที่มี tai.toml ใช้ `tai build` แล้วรันจาก build/debug หรือ `tai build --native --release` แล้วรันจาก build/release การใช้ `--release` เพียงอย่างเดียวเลือกโฟลเดอร์ release แต่ไม่ได้เรียก rustc โปรแกรมหน้าต่างบน Mac ใช้ `--app` ได้ทั้งสองแบบ การลงนามแบบ ad hoc สำหรับทดสอบในเครื่องไม่ใช่การรับรองโดย Apple

## โค้ดเครื่องและความเร็ว

`tai run` และโปรแกรมจาก `tai build` แปลงลูปและฟังก์ชันที่ทำงานมากเป็นคำสั่ง CPU ให้เองระหว่างรัน ไม่ต้องแก้โค้ดหรือติดตั้ง Rust ใช้ได้กับค่าทุกชนิด ทั้งตัวเลข ข้อความ Array, Dict, struct และค่าที่รู้ชนิดตอนรัน เช่น ผลจาก `json_decode` หรือ `db_query` ลอง `tai run examples/machine_code.tai` `examples/branches.tai` `examples/fast_arrays.tai` และ `examples/fast_calls.tai`

เขียนแบบนี้แล้วเร็ว

- เขียนค่าใหม่กลับลงตัวเดิม เช่น `xs = push(xs, x)`, `xs = set_at(xs, i, x)`, `d = put(d, "a", 1)` และ `s = s + "x"` Tai แก้ของเดิมโดยไม่คัดลอก ใช้ได้กับค่าที่ซ้อนอยู่ข้างใน เช่น `grid = set_at(grid, y, set_at(grid[y], x, 1))` และค่าที่ส่งให้ฟังก์ชันแก้แล้วรับกลับ เช่น `xs = add(xs, 5)`
- ถ้าตัวแปรอื่นยังใช้ค่าเดิมอยู่ Tai คัดลอกก่อนแก้ ค่าที่ตัวแปรอื่นเห็นจึงไม่เปลี่ยน การเก็บค่าเดิมไว้ทุกรอบของลูปทำให้ช้าและใช้ RAM มากขึ้น
- คิวที่นำของออกจากด้านหน้าด้วย `slice(q, 1, len(q))` ต้องเลื่อนของที่เหลือทุกครั้ง ถ้าคิวยาวให้จำตำแหน่งหัวแถวไว้ในตัวแปรแล้วอ่าน `q[head]` แทน
- การอ่านฐานข้อมูลเป็นไฟล์หลายครั้งติดกันเร็วขึ้นเมื่ออยู่ระหว่าง `db_begin` กับ `db_commit`

สิ่งที่ควรรู้

- ผลลัพธ์ ข้อความผิดพลาด และการตรวจเลขล้นเหมือนเดิม โปรแกรมที่ผิดหลังคำนวณตัวเลขนานอาจใช้เวลาเพิ่ม เพราะ Tai ต้องรันส่วนนั้นใหม่เพื่อบอกบรรทัดที่ผิด
- โปรแกรมที่ใช้โค้ดเครื่องใช้ RAM เพิ่มราว 2 MB โปรแกรมสั้น ๆ ที่ไม่ได้ทำงานซ้ำไม่สร้างโค้ดเครื่อง
- ลูปที่พิมพ์ใน REPL คัดลอกค่าของตัวแปรนอกลูปหนึ่งครั้งก่อนแก้ เพื่อให้ตัวแปรยังอยู่ครบหลังเกิดข้อผิดพลาด
- ทำงานบน CPU แบบ ARM และ x86 รุ่น 64 บิต ถ้าระบบไม่ยอมให้สร้างโค้ดระหว่างรัน Tai ใช้ตัวรันเดิม
- `TAI_JIT=off` ปิดความสามารถนี้ และ `TAI_JIT=always` แปลงทันทีโดยไม่รอให้คุ้ม ใช้เทียบผลหรือหาสาเหตุเมื่อสงสัยว่าผลผิด
- ผู้ที่ลงนามโปรแกรมบน Mac แบบ hardened runtime ต้องใส่สิทธิ์ `com.apple.security.cs.allow-jit` จึงจะได้ความเร็วนี้ ถ้าไม่ใส่โปรแกรมยังทำงานถูกต้อง
- `tai build --native --release` เร็วกว่าอีกเล็กน้อยในงานส่วนใหญ่ เพราะปรับโค้ดทั้งโปรแกรมตั้งแต่ตอนสร้าง เหมาะกับโปรแกรมที่เขียนเสร็จแล้วและรันบ่อย

## ระบบที่รองรับ

แกนภาษาเหมือนกันทุกระบบ รันได้บน macOS, Linux และ Windows ส่วนที่ต่างกันมีดังนี้

- SQLite: macOS ใช้ไลบรารีของระบบ ระบบอื่นฝัง SQLite มากับโปรแกรม
- `window()`: macOS ใช้ AppKit ระบบอื่นเปิดเป็นหน้าเว็บในเบราว์เซอร์ที่ 127.0.0.1 พร้อมโทเคนสุ่มและลิงก์เปิดครั้งเดียว
  - `TAI_NO_BROWSER=1` ไม่เปิดเบราว์เซอร์เอง ลิงก์จะพิมพ์ทาง stderr
  - `TAI_BROWSER=<โปรแกรม>` ใช้โปรแกรมที่ระบุเปิดแทนค่าเริ่มต้นของระบบ
  - `TAI_WINDOW=browser` ใช้หน้าเว็บบน macOS แทน AppKit
  - `TAI_WINDOW=headless` ให้ `window_test` ทำงานโดยไม่เปิด UI
  - ปิดแท็บแล้วหน้าต่างจบหลังประมาณ 3 วินาทีถ้าไม่โหลดใหม่ ปุ่ม Close จบทันที
- `window_test` ใช้ได้ทุกระบบ
- Metal GPU ใช้ได้เฉพาะ macOS `device="auto"` ระบบอื่นใช้ CPU ส่วน `device="metal"` จะแจ้งข้อผิดพลาด "Metal requires macOS"
- `app_data_dir`: macOS ใช้ ~/Library/Application Support, Linux ใช้ $XDG_DATA_HOME หรือ ~/.local/share, Windows ใช้ %APPDATA%
- `tai build` แบบ Native ของโปรแกรมที่ใช้ SQLite หรือ window ทำได้เฉพาะ macOS ในตอนนี้ และ `--app` ใช้ได้เฉพาะ macOS

ตรวจฝั่งนักพัฒนา: `bash scripts/check_targets.sh` ตรวจชนิดสำหรับ Linux และ Windows จากเครื่องไหนก็ได้ `cargo test --test examples` เทียบผลตัวอย่างกับ tests/golden (สร้างใหม่ด้วย `TAI_BLESS=1`) และ CI (.github/workflows/ci.yml) รัน fmt, clippy -D warnings และ test ครบทั้งสามระบบเมื่อเปิดใช้ GitHub Actions ของบัญชีแล้ว (ตอนนี้ยังปิดอยู่)

## เทียบ pipeline ด้วย tai compare

เขียนแต่ละแบบเป็นคนละไฟล์ แล้วให้ Tai รันสลับกันเพื่อหาว่าตัวไหนเร็วและใช้ทรัพยากรน้อย ลองจากโฟลเดอร์หลักของโปรเจกต์:

```sh
tai compare examples/compare/small.tai examples/compare/large.tai --min-score 0.8 -- examples/points.csv
```

- ให้ทุกไฟล์พิมพ์คะแนนด้วย `print("score:", ค่า)` ค่ามากดีกว่า ถ้าพิมพ์หลายครั้ง Tai ใช้บรรทัดสุดท้าย
- `--min-score N` ตัดไฟล์ที่คะแนนต่ำสุดจากทุกรอบไม่ถึง N ส่วน `--runs N` กำหนดจำนวนรอบ ค่าเริ่มต้นคือ 5 และอุ่นเครื่องเพิ่ม 1 รอบ
- ข้อความหลัง `--` ส่งให้ทุกไฟล์เหมือนกัน อ่านด้วย `args()` ใช้ส่ง path ข้อมูลเพื่อให้ทุกไฟล์ใช้ข้อมูลชุดเดียวกัน
- time เป็นเวลากลาง memory เป็น RAM สูงสุด และ cpu เป็นเวลางานรวมทุกแกน

| ป้ายในตาราง | ความหมาย |
|---|---|
| `best` | เหลือตัวเดียวหลังตัดตัวที่แพ้และไม่ผ่าน |
| `fastest`, `least memory`, `highest score`, `least cpu` | ดีที่สุดในด้านนั้น แต่มีตัวอื่นดีกว่าในด้านอื่น จึงต้องเลือกตามงาน |
| `in between` | ไม่ได้ดีที่สุดด้านใด แต่ไม่มีตัวไหนดีกว่าครบทุกด้าน |
| `beaten by X` | X ไม่แย่กว่าในทุกด้าน และดีกว่าอย่างน้อยหนึ่งด้าน |

เวลา RAM และ CPU ที่ต่างกันไม่เกิน 5% หรือต่างไม่ถึง 5 ms, 1 MB และ 20 ms ตามลำดับ นับว่าเท่ากัน

ทุกไฟล์ถูกรันจริงหลายรอบ จึงต้องรันซ้ำได้ เช่น ใช้ `overwrite_text` แทน `write_text` และไม่ควรมีคำสั่งส่งข้อมูลที่ทำซ้ำไม่ได้ Tai ไม่วัด RAM ของ GPU พลังงาน ดิสก์ หรือเครือข่าย ถ้า pipeline เรียกโปรแกรมอื่น ให้อ่านหมายเหตุใต้ตาราง และใช้ตัวเลขเทียบเฉพาะในคำสั่งเดียวกันบนเครื่องเดียวกัน

## ทดลองทำโปรเจกต์แรกด้วย Point Studio

เริ่มจากโฟลเดอร์ที่ต้องการเก็บโปรเจกต์ ใช้ Tai รุ่นพัฒนาที่มี --studio ใน `tai --help`

```sh
tai new demo --studio
cd demo
tai test
tai run
tai run -- web 0
```

เปิดลิงก์ใน Terminal เพื่อดูผลและตาราง เปลี่ยนเส้นทางเป็น /results เพื่อดู JSON กด Control+C เพื่อหยุดเว็บ แล้วใช้ `tai run -- app` และค้นหาคำว่า “เหนือ” ทั้งสองหน้าจอใช้ผลรอบล่าสุดจาก SQLite หากแก้ points.csv ให้รัน `tai run` อีกครั้งก่อนโหลดหน้าใหม่

คำสั่ง `tai build -o studio` ฝังโปรแกรมและตัวรัน ใช้ `./studio` จากโฟลเดอร์ที่มี points.csv ได้โดยไม่ต้องติดตั้ง Rust บนเครื่องปลายทาง สำหรับ Native บน Mac ใช้ `tai build --native --release -o studio_fast` ดูรายละเอียดใน README.md ที่สร้างในโปรเจกต์

## 0.0.30 • เลือกอุปกรณ์เฉพาะตอนฝึกโมเดล

รัน `tai run examples/train_device.tai` หรือพิมพ์ `tnet` ใน VS Code

```tai
seed(42)
x = tensor([[0,0],[0,1],[1,0],[1,1]])
y = tensor([[0],[1],[1],[0]])
model = sequential([dense(2,8), tanh(), dense(8,1), sigmoid()])
loss = train(model, x, y, epochs=500, lr=0.03, device="auto")
print(last_backend(), loss)
print(accuracy(predict(model,x),y))
```

ถ้าไม่ใส่ device จะใช้โหมดที่ตั้งไว้ในโปรแกรม ระบุ "cpu" เพื่อใช้ CPU, "metal" เพื่อบังคับ Metal หรือ "auto" ให้ Tai เลือกตามขนาดงาน หลัง train จะคืนโหมดเดิมแม้เกิดข้อผิดพลาด การบังคับ Metal เมื่อใช้ไม่ได้จะแจ้งข้อผิดพลาด ลอง auto ก่อนสำหรับโมเดลเล็ก การคำนวณ Float32 อาจต่างกันเล็กน้อยตามอุปกรณ์และวิธีคูณเมทริกซ์

รุ่นนี้ใช้บัฟเฟอร์ gradient ซ้ำในกราฟเดียวกันและลดการสร้างเมทริกซ์ transpose บน macOS ดู [ผลการวัดเวลา RAM และค่าพารามิเตอร์](benchmarks/training/REPORT.md)

## 0.0.29 • ลดเวลา Build และหน่วยความจำของ DataFrame

ใช้คำสั่งเดิมได้เลย Compiler เลือก runtime ขนาดเล็กให้โปรแกรมที่ใช้ค่าพื้นฐาน เช่น การวนลูปคำนวณจำนวนเต็ม ฟังก์ชันแบบระบุชนิด และ print เมื่อใช้ตาราง อาร์เรย์ AI หรือคำสั่งที่ต้องการ runtime เต็ม Compiler จะเลือกให้เอง ผลการวัดโปรแกรมเล็กดู [รายงาน Compiler](benchmarks/compiler/REPORT.md)

```tai
df = dataframe({"price":[9,20,30,50]})
rows = df |> filter(price >= 20) |> head(2)
print(sum(rows.price), mean(rows["price"]))
```

ผลคือ `50 25` เมื่อเลือกแถวต่อเนื่องด้วย head หรือกรองเลขจำนวนเต็มบนตารางใหญ่ Tai เก็บขอบเขตแทนเลขแถวทุกตัว การเรียก sum และ mean บนตัวแปรตารางและชื่อคอลัมน์โดยตรงช่วยลดการคัดลอก ถ้าต้องใช้อาร์เรย์แยกยังเขียน `prices = rows.price` ได้ ดู [การวัดบน 2 ล้านแถว](benchmarks/views/REPORT.md)

## 0.0.28 • ตรวจแพ็กเกจและย้ายโปรเจกต์แบบออฟไลน์

ทดลองจากโฟลเดอร์ที่มี examples โดยใช้ CLI ที่ติดตั้งแล้ว

```sh
cd examples/packages/report
tai tree
tai lock --check
tai test
tai run
tmp=$(mktemp -d)
tai vendor "$tmp/รายงาน ทดสอบ"
cd "$tmp/รายงาน ทดสอบ"
tai lock --check
tai build --native --release
./build/release/report
```

หากใช้ไฟล์จาก ZIP โดยไม่ติดตั้ง ให้ตั้ง `cli="$PWD/tai"` ก่อนเข้า examples แล้วใช้ `"$cli"` แทนคำสั่ง tai ผลจากทั้งสองโหมดควรได้ `ค่าเฉลี่ยจาก 3 ค่า = 18`

```text
report 0.1.0
├── labels 0.1.0
│   └── samples 0.1.0
└── statslib 0.1.0
    └── samples 0.1.0 (*)
```

- `tai tree` แสดงชื่อ รุ่น และลำดับการอ้างอิง เครื่องหมาย (*) หมายถึงมีแพ็กเกจนี้อยู่ก่อนแล้ว ไฟล์ในโฟลเดอร์เดียวกันมีสิทธิ์ถูก import ก่อนชื่อแพ็กเกจ ถ้าเทสต์ import samples ให้ตั้งชื่อไฟล์ test_samples.tai เพื่อไม่ให้ชื่อตรงกับโมดูล
- `tai lock --check` ตรวจ tai.lock โดยไม่แก้ไฟล์ ใช้ใน CI ได้ เมื่อไม่พบล็อกหรือข้อมูลไม่ตรงจะจบด้วยรหัสผิดพลาด ตรวจการแก้ไขของไลบรารีก่อนใช้ `tai lock` เพื่อยอมรับการเปลี่ยนแปลง ล็อกนี้ครอบคลุมแพ็กเกจที่อ้างถึง ส่วนซอร์สแอปหลักยังแก้ได้ตามปกติ
- `tai vendor` สร้าง portable/ ที่รากโปรเจกต์ หรือ `tai vendor DIR` เพื่อเลือกปลายทางเทียบกับตำแหน่งปัจจุบัน โฟลเดอร์แม่ต้องมีอยู่ก่อน และปลายทางต้องยังไม่มีอยู่ เก็บต้นฉบับและล็อกเดิมไว้ทุกครั้ง บน Mac โปรแกรมสร้างสำเนาในโฟลเดอร์ชั่วคราวแล้วเปลี่ยนชื่อเมื่อสำเร็จ
- สำเนารวม tai.toml, tai.lock, ไฟล์ .tai และ .nora ใน src/ และ tests/ ของโปรเจกต์ และซอร์สไลบรารีที่ตรวจล็อกแล้วใน vendor/ แต่ละแพ็กเกจมีพาธสัมพัทธ์และล็อกที่สร้างใหม่ให้ตรงกับพาธใหม่ รวม README.md และไฟล์ LICENSE, NOTICE, COPYING ชื่อมาตรฐานที่รองรับ ตรวจเอกสารและข้อมูลส่วนตัวในซอร์สก่อนส่งให้ผู้อื่น
- ไฟล์ข้อมูล CSV, SQLite, รูปภาพ, .env และผล build ไม่ถูกคัดลอกอัตโนมัติ ให้นำไฟล์ข้อมูลที่จำเป็นไปด้วย ไม่รองรับ symlink ในโฟลเดอร์ซอร์สและเทสต์ โปรแกรมยังใช้แพ็กเกจในเครื่องเท่านั้น เครื่องปลายทางต้องมี Tai สำหรับ run และมี rustc กับเครื่องมือลิงก์ของแพลตฟอร์มสำหรับ build --native
- `tai test` อ่าน dependency ที่ผ่านการตรวจหนึ่งครั้งต่อชุดทดสอบ แต่ละไฟล์ยังใช้ VM ของตัวเอง หากเปลี่ยนซอร์สไลบรารีระหว่างรัน ให้เริ่มชุดทดสอบใหม่
- [ตัวอย่างโปรเจกต์](examples/packages/report/src/main.tai) · [ผลทดสอบความเร็วและ RAM](benchmarks/packages/REPORT.md) · [ทดสอบย้ายโปรเจกต์](scripts/check_packages.py)

## 0.0.27 • หน้าต่าง Native บน macOS

ลอง `tai run examples/window.tai` หรือพิมพ์ `twindow` ใน VS Code แล้วใส่ชื่อและกด Enter

```tai
fn greet(event: Dict) -> Dict {
    if event.action == "open" { return {"message":"พิมพ์ชื่อแล้วกด Enter"} }
    return {"message":"สวัสดี " + event.text}
}

window({"title":"Hello Tai", "placeholder":"ชื่อของคุณ", "buttons":["ทักทาย"]}, greet)
```

สร้างแอปบันทึกประวัติที่เปิดผ่าน Finder ได้จากโฟลเดอร์ที่มี examples

```sh
tai build examples/desktop.tai --native --release --app -o "Tai Data Studio.app"
open "Tai Data Studio.app"
```

ถ้ามีไฟล์ปลายทางแล้วให้เปลี่ยนชื่อใหม่ แอปลงนามแบบ ad hoc สำหรับทดลองในเครื่อง ยังไม่ได้ผ่าน Apple Notarization คอมไพล์บน Mac ที่มี rustc และ Command Line Tools เมื่อสร้างเสร็จสามารถเปิดแอปได้โดยไม่ต้องรันเซิร์ฟเวอร์หรือติดตั้ง Tai บนเครื่องที่ใช้แอป

- [Tai Data Studio](examples/desktop.tai) เก็บประวัติที่ `~/Library/Application Support/Tai Data Studio/history.sqlite` เมื่อไม่ระบุพาธ รับตัวเลขคั่นด้วยจุลภาค กด Enter เพื่อบันทึก หรือใส่คำค้นแล้วกดค้นหา แสดงไม่เกิน 20 รายการล่าสุด เลือกแถวแล้วกดลบเพื่อลบรายการนั้นทันที ใช้ฐานข้อมูลทดสอบแยกจากไฟล์จริงเมื่อลองลบ
- `tai run examples/desktop.tai history.sqlite` และ `tai run examples/history.tai history.sqlite` ใช้ไฟล์เดียวกันเมื่อรันจากโฟลเดอร์เดียวกัน ทั้งคู่ import [history_store.tai](examples/history_store.tai) กดแสดงทั้งหมดเพื่อโหลดข้อมูลใหม่จากไฟล์
- `app_data_dir("ชื่อแอป")` สร้างโฟลเดอร์ใต้ Application Support ของผู้ใช้และคืนพาธเป็น String
- `window(config, handler)` เปิดหน้าต่าง AppKit หนึ่งบาน รอจนผู้ใช้ปิดแล้วคืน Dict สุดท้ายจาก handler ฟังก์ชัน handler ต้องรับ Dict หนึ่งตัวและคืน Dict โค้ดทำงานบน main thread จึงควรหลีกเลี่ยงงานคำนวณยาวใน handler
- config รองรับ title, label, placeholder และ buttons (ชื่อปุ่มไม่ซ้ำ 1–4 ปุ่มและต้องวางได้ใน 1 แถว) ปุ่มแรกใช้ Enter ได้ ใส่ columns เป็น Array ของชื่อคีย์ไม่เกิน 6 คอลัมน์ และ headers เพื่อกำหนดชื่อที่แสดงบนตาราง
- event.action เป็น "open" ครั้งแรก จากนั้นเป็นชื่อปุ่ม event.text คือข้อความปัจจุบัน event.selected เป็น Dict ของแถวที่เลือก รวมคีย์ที่ไม่ได้แสดง หรือ {} เมื่อไม่ได้เลือก event.state เริ่มต้นเป็น {} และเก็บค่าจาก handler รอบก่อน เช่น Database โดยไม่ต้องส่งต่อไปให้ AppKit
- คืน message เพื่อแสดงผล คืน text เพื่อเปลี่ยนช่องกรอก คืน state เพื่อส่งข้อมูลไปยังรอบถัดไป คืน rows เป็น Array ของ Dict ไม่เกิน 10,000 แถวเพื่อแทนตารางและล้างการเลือกแถว ถ้าไม่ส่ง text, rows หรือ state ค่านั้นจะคงเดิม ข้อมูลที่แสดงในแต่ละเซลล์ต้องเป็นค่าสเกลาร์
- `window_test(config, events, handler)` สร้างคอนโทรล AppKit จริงนอกจอ ใช้บน Mac ที่มีเซสชันกราฟิก events เป็น Array เช่น `[{"action":"ทักทาย","text":"Tai"}]` ใส่ row เริ่มที่ 0 เพื่อเลือกแถว ปิดเองเมื่อจบรายการ ใช้ `python3 scripts/check_ui.py ./tai` ในแพ็กเกจที่แตกแล้วเพื่อตรวจทั้งสองโหมด
- ขอบเขตรุ่นทดลองนี้คือฟอร์มข้อความหนึ่งช่อง ปุ่ม และตารางอ่านอย่างเดียวในหน้าต่างขนาดคงที่ ดู [ผลวัดเวลาและ RAM](benchmarks/ui/REPORT.md)

## 0.0.26 • SQLite และ DataFrame

ทดลอง `tai run examples/sqlite.tai` หรือใช้ snippet `tdb` ใน VS Code ตัวอย่างนี้ใช้ฐานข้อมูลชั่วคราวใน RAM

```tai
db = db_open(":memory:")
db_execute(db, "CREATE TABLE products (name TEXT, price REAL)", [])
db_many(db, "INSERT INTO products VALUES (?, ?)", [["ชา", 45.0], ["กาแฟ", 65.0]])
rows = db_query(db, "SELECT name FROM products WHERE price > ?", [50])
print(rows[0].name)
items = db_frame(db, "SELECT name, price FROM products ORDER BY price", [])
print(mean(items.price))
db_close(db)
```

ทดลองเว็บบันทึกประวัติในไฟล์แยกด้วย `tai run examples/history.tai history.sqlite` แล้วเปิด [หน้าเว็บ](http://127.0.0.1:8083/) ลองใส่ `3, 1, 2` แล้วกดบันทึก ปิดด้วย Ctrl+C จากนั้นเริ่มอีกครั้งโดยใช้พาธเดิม หน้าเว็บค้นหาและแสดง 20 รายการล่าสุดที่ตรงเงื่อนไข ลบทีละรายการได้ และเปิดข้อมูล CSV ล่าสุดสูงสุด 1,000 รายการที่ /history.csv ใช้ไฟล์ทดสอบเฉพาะตัวอย่างนี้ เพราะโปรแกรมจะสร้างตาราง tai_history และเขียนข้อมูลทันทีที่ส่งฟอร์ม การส่งฟอร์มซ้ำจะบันทึกซ้ำ

- `db_open(path)` คืน Database, สร้างไฟล์เมื่อยังไม่มี และเปิดการตรวจ foreign keys โดยอัตโนมัติ ใช้บน Mac ที่มี SQLite ของระบบ
- `db_execute(db, sql, params)` รับคำสั่งเดียวที่ไม่คืนคอลัมน์ คืนจำนวนแถวที่เปลี่ยนโดยตรง เช่น INSERT, UPDATE, DELETE ส่ง [] หากไม่มีพารามิเตอร์ ใช้ ? สำหรับค่าที่รับจากผู้ใช้ ชื่อตารางและ SQL ควรกำหนดในโปรแกรม
- `db_many(db, sql, rows)` รับ Array ของ Array เตรียม SQL ครั้งเดียว รองรับคำสั่งที่เริ่มด้วย INSERT, UPDATE, DELETE หรือ REPLACE ไม่มี RETURNING ใช้ savepoint เพื่อย้อนชุดที่ล้มเหลวและใช้ร่วมกับธุรกรรมภายนอกได้ กฎ ON CONFLICT ROLLBACK ของ SQLite อาจย้อนธุรกรรมภายนอกด้วย
- `db_query(db, sql, params)` คืน Array ของ Dict และ `db_frame(db, sql, params)` คืน DataFrame แบบคอลัมน์ ทั้งสองแบบโหลดผลลัพธ์ทั้งหมดลง RAM ใช้ WHERE, LIMIT และเลือกเฉพาะคอลัมน์ที่ต้องการ ตั้งชื่อคอลัมน์ซ้ำให้ต่างกันด้วย AS รองรับคำสั่งอ่านที่คืนคอลัมน์
- `db_write(db, table, df)` สร้างตารางใหม่จาก DataFrame และคืนจำนวนแถว ชนิดคอลัมน์เป็น INTEGER, REAL หรือ TEXT ตามข้อมูล ถ้ามีตารางชื่อนั้นแล้วหรือเขียนไม่ครบจะไม่เปลี่ยนฐานข้อมูล ใช้ในธุรกรรมที่เปิดอยู่ได้
- สำรองฐานข้อมูลที่กำลังเปิดด้วย `db_execute(db, "VACUUM INTO ?", ["backup.sqlite"])` และกู้คืนโดยเปิดไฟล์สำรอง
- ส่ง Int, String, Float32, Float64, Bool หรือ `na()` ได้ Bool เก็บเป็น 0 หรือ 1 และ Unit ผูกเป็น NULL ผลลัพธ์ INTEGER, REAL, TEXT และ NULL กลับเป็น Int, Float64, String และ Missing ตามลำดับ ตรวจด้วย `is_na` ยังไม่รองรับ BLOB โดยตรง ใช้ hex(column) เมื่ออยากได้ข้อความแทน
- `db_begin(db)` เริ่มธุรกรรม `db_commit(db)` ยืนยัน และ `db_rollback(db)` ย้อนการเปลี่ยนแปลง ใช้ `attempt(...)` รับข้อผิดพลาด การปิดด้วย `db_close(db)` มีผลกับทุกตัวแปรที่อ้างถึง connection เดียวกันและทำให้ธุรกรรมค้างถูกย้อน
- [ผลวัดบน Mac](benchmarks/sqlite/REPORT.md) และ [ชุดตรวจการบันทึกข้ามการเปิดโปรแกรม](scripts/check_sqlite.py) ใช้กับตัวอย่างใน ZIP ได้

## 0.0.25 • สร้างเว็บด้วย Tai

ลอง `tai run examples/dashboard.tai` แล้วเปิด [Tai Data Studio](http://127.0.0.1:8082/) ป้อน `3, 1, 2` และกด **คำนวณ** เพื่อดูสถิติทั้งหกค่า ปิดเซิร์ฟเวอร์ด้วย Ctrl+C

สร้างหน้าแรกด้วย snippet `tpage` ใน VS Code หรือลองเขียนไฟล์ site.tai เอง

```tai
fn site(req: Dict) -> Dict {
    title = "สวัสดี Tai"
    body = element("main", [
        element("h1", title),
        element("p", {"class": "intro"}, "กรอกข้อมูลเพื่อเริ่มต้น")
    ])
    return html_response(200, html_page(title, body))
}

serve(8082, site)
```

- `element(tag, children)` สร้างองค์ประกอบ HTML ใส่ Dict ตรงกลางเพื่อกำหนดแอตทริบิวต์ได้ ลูกเป็นข้อความ ตัวเลข Bool โหนด หรือ Array ของค่าเหล่านี้ สำหรับ input, br, hr, img ส่งลูกเป็น `""`
- `html_page(title, children)` สร้างเอกสารเป็น String ใช้ `write_text("index.html", html_page("Tai", element("h1", "Hello")))` เพื่อส่งออกไฟล์โดยไม่เปิดเซิร์ฟเวอร์
- `html_page(title, "/style.css", children)` โหลด CSS จากเส้นทางในเครื่อง ต้องกำหนดให้ handler คืน `css_response(200, styles())` เมื่อ `req.path == "/style.css"` ดู [ตัวอย่างเต็ม](examples/dashboard.tai)
- `component("tai-card", "/style.css", children)` สร้างโฮสต์ที่มี Declarative Shadow DOM แยกสไตล์ของแต่ละส่วน ใช้ `:host` เพื่อจัดรูปแบบกรอบภายนอก หรือเว้นอาร์กิวเมนต์ CSS ถ้าไม่ต้องการสไตล์ ใช้ snippet `tcomponent` เพื่อสร้างฟังก์ชันที่เรียกซ้ำได้ ต้องใช้เบราว์เซอร์ที่รองรับ Declarative Shadow DOM
- `form_decode(req.body)` รับ application/x-www-form-urlencoded และ `form_decode(req.query)` รับข้อความหลัง ? คืน Dict ของ String รองรับ UTF-8, + และ %HH จำกัด 256 ช่อง ชื่อซ้ำหรือข้อมูลเข้ารหัสผิดจะคืนข้อผิดพลาด ใช้ `attempt(form_decode(req.body).numbers)` เพื่อจัดการกรณีขาดช่อง numbers
- ตัวสร้างหน้าแปลงอักขระพิเศษในข้อความและแอตทริบิวต์ ตรวจชนิดแท็กและจำกัด URL ให้ขึ้นต้นด้วย / ภายในเครื่องหรือ # ใช้ข้อความจากผู้ใช้เป็นลูกของ element เท่านั้น อย่าส่งข้อความจากผู้ใช้เข้า `html_response` หรือ `css_response` โดยตรง เพราะทั้งคู่ส่งเนื้อหาดิบ
- ขนาดเอกสารสูงสุด 8 MiB ความลึกสูงสุด 64 ชั้น นับจากรากที่ 0 และจำกัด 100,000 ค่าในต้นไม้ HTML รุ่นนี้สร้างหน้าจากเซิร์ฟเวอร์ ปิดการรันสคริปต์บนหน้า HTML และใช้ข้อจำกัดของเซิร์ฟเวอร์ในรุ่น 0.0.24

ดู [ผลวัดแบบฟอร์มและสถิติ](benchmarks/html/REPORT.md) หรือคอมไพล์ด้วย `tai build examples/dashboard.tai --native --release -o dashboard` แล้วรัน `./dashboard`

## 0.0.24 • สร้าง HTTP API บน Mac

รัน `tai run examples/api.tai` แล้วเปิด [หน้า health](http://127.0.0.1:8080/health) หรือใช้ Terminal อีกหน้าต่างหนึ่ง

```sh
curl -i http://127.0.0.1:8080/health
curl -i -H 'Content-Type: application/json' -d '{"message":"สวัสดี"}' http://127.0.0.1:8080/echo
```

กด Ctrl+C เพื่อปิดเซิร์ฟเวอร์ ถ้าพอร์ต 8080 มีผู้ใช้อยู่ ให้เปลี่ยนเลขพอร์ตในไฟล์หรือใช้ 0 เพื่อให้ระบบเลือกแล้วดู URL ที่พิมพ์ออกมา ใช้ snippet `tapi` ใน VS Code เพื่อเริ่มไฟล์ใหม่

```tai
fn api(req: Dict) -> Dict {
    if req.method == "GET" && req.path == "/hello" {
        return text_response(200, "สวัสดี")
    }
    return json_response(404, {"error": "not found"})
}

serve(8080, api)
```

- `serve(port, handler)` รับชื่อฟังก์ชันที่ประกาศไว้แล้ว มีพารามิเตอร์ Dict หนึ่งตัวและคืน Dict ใช้ `serve_n(port, count, handler)` เพื่อหยุดเมื่อรับครบจำนวนการเชื่อมต่อ รวมคำขอผิดรูปแบบ
- `req.method` รองรับ GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS ส่วน `req.path` และ `req.query` เป็นข้อความดิบแยกด้วย ? ยังไม่ได้ถอดรหัส URL ใช้ `req.headers["content-type"]` เพื่ออ่านชื่อ header ตัวเล็ก และตรวจด้วย `has` ก่อนอ่านคีย์ที่อาจไม่มี
- `req.body` เป็นข้อความ UTF-8 ใช้ `attempt(json_decode(req.body))` เพื่อจัดการ JSON ผิดรูปแบบ ดู [ตัวอย่าง](examples/api.tai) ข้อผิดพลาดใน handler ที่ไม่ได้จัดการจะส่ง HTTP 500 โดยไม่แสดงรายละเอียดแก่ client
- รุ่นทดลองใช้ HTTP/1.1 เฉพาะ 127.0.0.1 ประมวลผลทีละคำขอและปิดการเชื่อมต่อทุกครั้ง จำกัด header รวม 16 KiB และ body 1 MiB เวลารออ่านรวม 3 วินาที ต้องมี Content-Length เมื่อใช้ POST, PUT หรือ PATCH ไม่รองรับ header ซ้ำ, chunked, TLS หรือการเปิดบริการสาธารณะ
- คอมไพล์ด้วย `tai build examples/api.tai --native --release -o api` แล้วรัน `./api` ดู[ผลวัด HTTP](benchmarks/web/REPORT.md) และ[สคริปต์ทดสอบ](scripts/check_web.py)

ลองเชื่อม API กับสถิติแบบ R โดยรัน `tai run examples/stats_api.tai` แล้วส่งรายการตัวเลขจากอีก Terminal

```sh
curl -H 'Content-Type: application/json' -d '[3,1,2]' http://127.0.0.1:8081/summary
```

ผลที่ได้คือ `{"max":3.0,"mean":2.0,"median":2.0,"min":1.0,"q1":1.5,"q3":2.5}` หากข้อมูลไม่ใช่รายการตัวเลขหรือเป็นรายการว่าง ตัวอย่างนี้จะตอบ HTTP 422

## 0.0.23 • ใช้ Metal บน Mac

ลองด้วย `tai run examples/metal.tai` หรือพิมพ์ `tmetal` ใน VS Code

```tai
x = tensor_fill([2048, 2048], 1.5)
y = tensor_fill([2048, 2048], 2.0)
if metal_available() {
    set_device("metal")
}
z = x @ y
print(device(), last_backend(), tensor_at(z, [0, 0]))
set_device("auto")
```

Metal เร่งการคูณ Tensor Float32 ด้วย `@` และ `matmul` รวมถึงขั้นตอนคูณใน forward และ backward ส่วน activation, loss, optimizer และ DataFrame ทำงานบน CPU การเรียกแต่ละครั้งจะรอผลจนเสร็จ ใช้ `device()` ดูโหมด และ `last_backend()` ดูว่าใช้ตัวไหนคูณ Tensor ครั้งล่าสุด

- `auto` เป็นค่าเริ่มต้น ใช้ CPU เมื่อ Metal ใช้ไม่ได้หรือกำหนดจำนวน workers มากกว่า 0 สำหรับขนาด m×k คูณ k×n ทุกมิติต้องไม่น้อยกว่า 1024 และ m×k×n ต้องถึง 4096³ เมื่อข้อมูลอยู่บน CPU ทั้งคู่ เกณฑ์ลดเป็น 2048³ หรือ 1536³ เมื่อมีข้อมูลในบัฟเฟอร์ Metal หนึ่งหรือสองตัวตามลำดับ
- `set_device("cpu")` บังคับ CPU ส่วน `set_device("metal")` บังคับ GPU และแจ้งข้อผิดพลาดเมื่อใช้ไม่ได้ ตั้ง `TAI_DISABLE_METAL=1` ก่อนเปิดโปรแกรมเพื่อปิด Metal
- ใช้ `w_gpu = to_metal(w)` เมื่อคูณด้วยน้ำหนักคงที่ซ้ำ และ `to_cpu(w_gpu)` เพื่อเก็บผลบน CPU หากติดตาม gradient อยู่ ต้องใช้ `detach` ก่อนย้าย ซึ่งจะตัดการเชื่อมต่อกับกราฟเดิม
- การ build จากซอร์สบน Mac ต้องมี Apple clang และ SDK จาก Xcode หรือ Command Line Tools ดู[ผลวัดบน M5](benchmarks/metal/REPORT.md) ก่อนเลือกโหมดสำหรับงานสั้น

## 0.0.22 • สร้างและฝึก Neural Network

รันจากโฟลเดอร์โปรเจกต์ หรือพิมพ์ `tnet` ใน VS Code เพื่อสร้างตัวอย่าง

```tai
seed(42)
x = tensor([[0, 0], [0, 1], [1, 0], [1, 1]])
y = tensor([[0], [1], [1], [0]])
model = sequential([dense(2, 8), tanh(), dense(8, 1), sigmoid()])
train(model, x, y, epochs = 500, lr = 0.03)
print(accuracy(predict(model, x), y))
```

### ฝึกจาก CSV และเปิดโมเดลในโปรแกรมอื่น

```sh
tai run examples/network.tai
tai run examples/classify.tai points.taim
tai run examples/infer_model.tai points.taim
```

ตัวอย่างที่สองอ่าน examples/points.csv แยกข้อมูลฝึก 15 แถวกับข้อมูลทดสอบ 6 แถวด้วยคอลัมน์ test แล้วทำนาย 3 กลุ่มด้วย softmax ใช้ `save(model, "points.taim")` เพื่อสร้างไฟล์ใหม่ และ `model = load("points.taim")` เพื่ออ่านน้ำหนักกลับ ระบบจะไม่เขียนทับไฟล์เดิม ให้เลือกชื่อใหม่เมื่อฝึกซ้ำ ไฟล์เก็บโครงสร้างและน้ำหนักแบบ Float32 ไม่เก็บข้อมูลฝึก สถานะ Adam ชื่อคอลัมน์ หรือขั้นตอนเตรียมข้อมูล ต้องเรียงคอลัมน์และแปลงข้อมูลเหมือนตอนฝึก

ไฟล์โมเดลมีเลขรุ่นของรูปแบบอยู่ต้นไฟล์ ถ้าเปิดไฟล์ที่ไม่ใช่โมเดลของ Tai หรือไฟล์ที่บันทึกด้วยรูปแบบใหม่กว่า จะได้ข้อความที่บอกว่าเป็นกรณีใด โมเดลที่บันทึกไว้แล้วเปิดได้ตามเดิม

### ตั้งค่าการฝึก

- `dense(inputs, outputs)` สร้างชั้นเชื่อมต่อเต็มรูปแบบพร้อม bias ใช้ `relu()`, `sigmoid()`, `tanh()` หรือ `softmax()` เป็นชั้นถัดไปได้ เมื่อส่ง Tensor เข้าไป ฟังก์ชันเหล่านี้คำนวณค่าและรองรับ Gradient
- ข้อมูลเป็น Tensor, Array หรือ DataFrame ตัวเลข รูปแบบแถวต่อหนึ่งตัวอย่าง คอลัมน์ต่อหนึ่งคุณลักษณะ ข้อมูลมิติเดียวหมายถึงหนึ่งคอลัมน์ ถ้ามีตัวอย่างเดียวสองคุณลักษณะให้ใช้ `[[1, 2]]`
- `train` เปลี่ยนน้ำหนักของโมเดลที่ส่งเข้าไปและคืนค่า MSE เฉลี่ยถ่วงตามจำนวนตัวอย่างใน batch ของรอบสุดท้าย วัดก่อนอัปเดตแต่ละ batch ถ้าต้องการวัดโมเดลหลังฝึก ให้เรียก predict อีกครั้ง
- ค่าเริ่มต้นคือ `epochs = 100`, `batch_size = 32`, `optimizer = "adam"`, `lr = 0.01` และ `shuffle = true` เลือก `optimizer = "sgd"` ได้ สถานะ optimizer เริ่มใหม่ทุกครั้งที่เรียก train
- `accuracy` ใช้เกณฑ์ 0.5 สำหรับผลหนึ่งคอลัมน์ ถ้ามีหลายคอลัมน์ ให้ส่งคำตอบแบบ one-hot ระบบจะเลือกคอลัมน์ที่ได้คะแนนสูงสุด
- ขนาดสูงสุด 128 ชั้น รวม 67,108,864 พารามิเตอร์ ขึ้นกับหน่วยความจำของเครื่อง ข้อมูล DataFrame ต้องอยู่ในหน่วยความจำ แต่จะแปลงเป็น Float32 เฉพาะ batch ที่กำลังฝึก หากปิด shuffle จะไม่สร้างรายการดัชนีแถวสำหรับสับลำดับ

[ผลทดสอบเวลาและ RAM](benchmarks/network/REPORT.md) · [ตัวอย่างฝึก](examples/classify.tai) · [ตัวอย่างทำนาย](examples/infer_model.tai)

## 0.0.21 • ฝึกโมเดลด้วย Gradient อัตโนมัติ

ทดลอง `tai run examples/autograd.tai` และ `tai run examples/xor.tai` หรือพิมพ์ `ttrain` ใน VS Code

```tai
x = tensor([1, 2, 3, 4])
y = tensor([2, 4, 6, 8])
w = parameter(0.5)
for epoch in 0..100 {
    step(mse(x * w, y), 0.01)
}
print(w)
```

`parameter` รับตัวเลข Array หรือ Tensor แล้วสร้างพารามิเตอร์ Float32 ชนิด Tensor การกำหนดชื่อใหม่ให้พารามิเตอร์เดิมจะอ้างถึงน้ำหนักเดียวกัน ใช้ `detach(w)` เพื่อเก็บค่าขณะนั้นโดยไม่ติดกราฟ

`step(loss, rate)` คำนวณ Gradient และอัปเดตพารามิเตอร์ทุกตัวที่เชื่อมกับ loss ด้วย SGD แล้วคืนค่า loss ก่อนอัปเดตเป็น Float64 หากตรวจพบค่าที่ไม่จำกัดระหว่างอัปเดต จะไม่เปลี่ยนพารามิเตอร์ตัวใดเลย

ถ้าต้องการตรวจ Gradient ก่อนอัปเดต ใช้สามคำสั่งนี้แทน step ภายในลูป

```tai
loss = mse(x * w, y)
backward(loss)
print(grad(w))
update(w, 0.01)
```

- `backward` รับผลลัพธ์ที่มีค่าเดียวและเขียนทับ Gradient ของพารามิเตอร์ที่เชื่อมกับผลนั้น การใช้พารามิเตอร์เดียวหลายตำแหน่งจะรวมผลจากทุกเส้นทาง
- `zero_grad(w)` ล้าง Gradient และ `update` ล้าง Gradient เมื่อสำเร็จ คำนวณ loss ใหม่หลังเปลี่ยนพารามิเตอร์ทุกครั้ง
- ใช้ `tensor_sum` และ `tensor_mean` เมื่อต้องการย้อน Gradient ผ่านผลรวมและค่าเฉลี่ย ส่วน `sum`, `flatten` และ `tensor_at` ให้ค่าที่อยู่นอกกราฟ
- รองรับ + - * / พร้อม broadcasting, @ รวมถึง batch, relu, reshape, transpose และ mse ที่มีรูปทรงตรงกัน กำหนดอนุพันธ์ ReLU ที่ศูนย์เป็นศูนย์
- รองรับอนุพันธ์อันดับแรกและกราฟลึกไม่เกิน 1,024 ขั้น เก็บผลคำนวณไว้ตราบที่ยังอ้างถึงกราฟอยู่ ถ้าเก็บประวัติให้ใช้ detach หรือเก็บตัวเลขที่ step คืนมา
- ถ้าโปรแกรมเดิมประกาศฟังก์ชันชื่อเดียวกับคำสั่งฝึกโมเดล เช่น step ระบบจะใช้ฟังก์ชันที่ประกาศไว้

ดู [รายงานฝึก XOR](benchmarks/autograd/REPORT.md) และ [โค้ดตัวอย่าง](examples/xor.tai)

## 0.0.20 • Tensor และการคูณด้วย @

ลอง `tai run examples/tensor.tai` หรือพิมพ์ `tproj` ใน VS Code

```tai
x = tensor([[1, 2], [3, 4]])
y = tensor([[5, 6], [7, 8]])
print(x @ y)
bias = tensor([-20, 1])
output = relu(x @ y + bias)
print(output)
print(shape(output), sum(output))
```

`@` มีลำดับความสำคัญเท่ากับ `*` และเรียก matmul ส่วน `*` คูณทีละช่อง ใช้ + - * / กับตัวเลขหรือ Tensor ได้ ระบบเทียบขนาดจากแกนท้ายและขยายแกนที่มีขนาด 1 โดยอัตโนมัติ เวกเตอร์คูณเวกเตอร์ให้ Tensor ไม่มีแกน ใช้ `tensor_at(result, [])` อ่านค่าดังกล่าว การคูณหลายชุดใช้สองแกนท้ายเป็นเมทริกซ์

- `tensor_fill([2, 3], 0)` สร้าง Tensor สองแถวสามคอลัมน์
- `reshape(x, [4])` เปลี่ยนรูปโดยอ้างอิงข้อมูลเดิม
- `transpose(x)` สลับสองแกนท้ายและสร้างข้อมูลใหม่
- `tensor_at(x, [0, 1])` อ่านค่าจากดัชนีที่เริ่มนับจากศูนย์
- `flatten(x)` สร้าง Array ใหม่แบบ Float64 ตามลำดับแถว
- `relu(x)` เปลี่ยนค่าติดลบเป็นศูนย์

Tensor เก็บ Float32 แบบเรียงตามแถว สูงสุด 16 แกน 67,108,864 ค่าต่อก้อน แต่ละแกนต้องมีขนาดมากกว่าศูนย์ การแปลงเป็น Float32 อาจปัดเศษหรือเกินช่วงค่าได้ sum สะสมด้วย Float64

บน macOS โหมดอัตโนมัติใช้ไลบรารี BLAS ของระบบเมื่อ m × k × n ตั้งแต่ 16,384 (ตั้งแต่ 2,048 เมื่อ n เป็น 1) โดยไลบรารีจัดการเธรดเอง การคูณที่เล็กกว่านั้น ระบบอื่น และการตั้ง `set_workers(1)` หรือจำนวนบวกอื่น ใช้แกนคำนวณ CPU ของ Tai ซึ่งใช้คำสั่งเวกเตอร์ของชิปกับทุกขนาด (NEON บน ARM64 และ AVX2 กับ FMA บน x86-64 ที่มี) ผลทศนิยมอาจต่างกันเล็กน้อยตามลำดับการคำนวณและการปัดเศษของชิป ดู [รายงานเทียบ NumPy](benchmarks/tensor/REPORT.md)

## 0.0.19 • อ่าน CSV และจัดกลุ่มข้อมูล

```tai
sales = read_csv("examples/sales.csv")
report = sales
    |> group_by(category)
    |> summarize(orders = count(), total = sum(price), avg = mean(price))
print(report)
```

ใช้ `read_csv` เมื่ออยากเก็บข้อมูลทั้งตารางไว้ใช้ต่อ ถ้าต้องการเฉพาะผลรวมและมี RAM จำกัด เปลี่ยนเป็น `scan_csv` เพื่ออ่านทีละ 4,096 แถว ตัวอ่านรองรับช่องที่มีเครื่องหมายคำพูดหรือขึ้นบรรทัดใหม่ คอลัมน์ข้อความทั่วไปที่มีข้อความต่างกันไม่เกิน 4,096 ค่าและยาวไม่เกิน 128 ไบต์ต่อค่าใช้รหัส 16 บิตภายใน เมื่อเกินขอบเขตจะเปลี่ยนเป็นคอลัมน์ปกติโดยคงข้อความเดิม

group_by ให้เลขกับแต่ละกลุ่มตามลำดับที่พบครั้งแรก แล้วคิดผลแต่ละตัว เช่น sum กับ min แยกกันไปตามลำดับแถว ตารางใหญ่จึงใช้หลายแกนพร้อมกันได้และได้ผลเท่ากันทุกบิตไม่ว่าใช้กี่แกน ใช้ได้กับคีย์ทุกชนิด หลายคีย์ และทศนิยม ใช้ `set_workers(1)` เพื่อใช้แกนเดียว และ `set_workers(0)` เพื่อกลับสู่โหมดอัตโนมัติ

ดู [ผลทดสอบบน Mac M5](benchmarks/group/REPORT.md) และ [ข้อมูลดิบ](benchmarks/group/raw.csv)

## 0.0.18 • คำนวณหลายคอลัมน์พร้อมใช้หลายแกน

ลองรัน `tai run examples/pricing.tai` เพื่อคำนวณยอดมัดจำรวม 500

```tai
sales = dataframe({"price": [120, 90, 160, 140], "units": [2, 1, 3, 2]})
orders = sales
    |> mutate(amount = price * units)
    |> mutate(deposit = amount / 2.0)
    |> filter(amount >= 200)
print(sum(orders.deposit))
```

mutate และ filter ทำงานทีละคอลัมน์ รวมถึงคอลัมน์ที่มีค่าหายและตารางที่กรองหรือเรียงแล้ว โดยไม่แตะแถวที่ไม่อยู่ในผลลัพธ์ บน macOS แบ่งงานให้หลายแกนตั้งแต่ 131,072 แถว บน Windows และ Linux ตั้งแต่ราวสองล้านแถว เพราะที่นั่นการเริ่มหลายแกนใช้เวลามากกว่า เก็บลำดับเดิมเสมอ

ใช้ `set_workers(1)` เพื่อจำกัดงานเหล่านี้ไว้ที่แกนเดียว หรือ `set_workers(0)` เพื่อเลือกอัตโนมัติสูงสุด 8 workers ตามจำนวนแกนที่มี read_csv และ scan_csv ใช้หลายแกนกับไฟล์ที่ใหญ่กว่า 128 KB ส่วน write_csv ใช้เมื่อมีมากกว่า 8,192 แถว ดูผลทดสอบและวิธีวัดใน [รายงาน](benchmarks/columns/REPORT.md)

## 0.0.17 • เครื่องมือเขียนโค้ด

```sh
tai fmt main.tai
tai fmt main.tai --check
tai fmt main.tai --write
tai check main.tai
```

คำสั่งแรกแสดงผลใน Terminal ส่วน `--check` คืนสถานะผิดพลาดเมื่อรูปแบบต่างจากที่กำหนด ใช้ `--write` เพื่อบันทึกทับหลังตรวจไวยากรณ์และลำดับโทเคน

ใน VS Code ติดตั้ง tai.vsix จาก Install from VSIX แล้วเปิดไฟล์ .tai ใน workspace ที่ไว้ใจได้ ใช้ Shift+Option+F จัดรูปแบบ ใช้ Cmd+. ดู Quick Fix และ F12 ไปยังนิยามในไฟล์ ส่วนขยายเรียก `tai lsp` ผ่าน stdio โดยหา Tai จาก ~/.cargo/bin/tai แล้วจึงค้นใน PATH หรือระบุพาธเต็มของไฟล์โปรแกรมใน `tai.executablePath` แล้ว Reload Window

ระบบตรวจข้อความที่กำลังแก้โดยไม่รันโปรแกรม แสดงข้อผิดพลาดแรกและอ่านโมดูลที่ import จากดิสก์ การเติมคำและค้นหานิยามอิงชื่อในไฟล์ อาจสับสนเมื่อใช้ชื่อซ้ำต่างขอบเขต ให้บันทึกโมดูลก่อนตรวจไฟล์หลักอีกครั้ง

## 0.0.16 • เชื่อมตารางและจัดการค่าที่หายไป

รัน `./tai run examples/join.tai` จากโฟลเดอร์ ZIP หรือใช้ snippet `dfjoin` ใน VS Code

```tai
orders = dataframe({"id": [1, 2, 1, 3], "amount": [120, 300, 80, 50]})
customers = dataframe({"id": [1, 2], "region": ["เหนือ", "ใต้"]})
report = orders
    |> left_join(customers, id)
    |> fill_na(region, "ไม่ระบุ")
    |> group_by(region)
    |> summarize(total = sum(amount), orders = count())
print(report)
```

| คำสั่ง | แถวที่ได้ |
| --- | --- |
| inner_join | ทุกคู่ที่ตรงกัน |
| left_join | ทุกคู่ที่ตรงกัน และแถวซ้ายที่ไม่มีคู่โดยเติม NA ทางขวา |
| semi_join | เฉพาะแถวซ้ายที่มีคู่ เก็บแต่ละแถวซ้ายครั้งเดียว |
| anti_join | เฉพาะแถวซ้ายที่ไม่มีคู่ |

คีย์ต้องมีชื่อและชนิดตรงกันในทั้งสองตาราง ตัวเลข Int กับ Float64 ถือเป็นคนละคีย์ ใช้หลายคอลัมน์ได้ เช่น `sales |> left_join(stores, store, market)` หรือ `left_join(sales, stores, ["store","market"])` ถ้าส่วนใดของคีย์เป็น NA จะไม่มีคู่ ลำดับผลยึดแถวซ้ายแล้วตามด้วยแถวขวา คอลัมน์ชื่อซ้ำที่ไม่ใช่คีย์จะเติม _right จนได้ชื่อใหม่

ใช้ DataFrame หรือ CsvScan ทางซ้าย และ DataFrame ทางขวา หากใช้ scan_csv ให้ต่อด้วย summarize เพื่อเริ่มอ่าน ตารางด้านขวาและดัชนีอยู่ใน RAM ตลอดการสรุป คีย์ซ้ำทั้งสองด้านจะทำให้จำนวนคู่เพิ่มตามผลคูณของจำนวนแถวที่ตรงกัน แม้จะสตรีมด้านซ้ายก็ตาม

### ข้อมูลที่ขาดหาย

```tai
data = dataframe({"price": [10, na(), 30]})
print(is_na(data.price[1]))
print(data |> fill_na(price, 0))
print(data |> drop_na(price))
```

ใช้ `read_csv_as("orders.csv", {"id":"String", "amount":"Float64?"})` เพื่ออ่านช่องว่างเปล่าหรือข้อความ NA ใน amount เป็นค่าหาย ใช้ schema เดียวกันได้กับ scan_csv_as ชนิดที่รับค่าหายคือ Int?, Float64? และ String? ส่วน read_csv และ scan_csv แบบเดิมยังคงกฎเดิม ถ้าพบช่องว่างในคอลัมน์ตัวเลขจะหยุดและบอกแถวกับคอลัมน์ filter ข้ามแถวที่เป็น NA, mutate ให้ผลเป็น NA และ arrange วาง NA ไว้ท้ายเสมอ ใช้ fill_na หรือ drop_na ก่อน summarize, group_by, sum หรือ mean ส่วน count() นับทุกแถว write_csv ส่งออก NA เป็นช่องเปล่า และ json_encode ส่งออกค่า na() เป็น null

ดูผลการวัดและข้อจำกัดใน benchmarks/join/REPORT.md

## 0.0.15 • สรุปข้อมูลจาก CSV ทีละชุด

จากโฟลเดอร์ที่แตก ZIP รัน `./tai run examples/stream.tai examples/sales.csv` หรือวางตัวอย่างนี้ลงไฟล์ .tai แล้วรันจากโฟลเดอร์เดียวกัน

```tai
sales = scan_csv("examples/sales.csv")
result = sales
    |> select(category, price)
    |> filter(price > 100)
    |> group_by(category)
    |> summarize(total = sum(price), orders = count(), average = mean(price))
    |> arrange(category)
print(result)
```

ใช้ `scan_csv` เมื่อสนใจผลสรุป และใช้ `read_csv` เมื่อต้องการตารางเต็มเพื่อเข้าถึงแต่ละแถว ชนิด `CsvScan` เก็บแผนอ่านไฟล์ไว้จนถึง `summarize` เมื่อเรียกซ้ำจะอ่านไฟล์ใหม่ เลือก `select` เป็นขั้นแรกเพื่อข้ามการแปลงค่าของคอลัมน์ที่ไม่ได้ใช้ โดยยังตรวจรูปแบบ CSV และจำนวนฟิลด์

ก่อนสรุปใช้ select, filter, mutate และ group_by ได้ ผลจาก summarize เป็น DataFrame ที่เรียงลำดับ ดูด้วย head หรือบันทึกด้วย write_csv ได้ การจัดกลุ่มหลายคอลัมน์ใช้ `group_by(region, category)` กับตารางที่มีทั้งสองคอลัมน์ ตัวช่วยใน VS Code ใช้คำว่า dfscan

Tai อ่านครั้งละ 4,096 แถว เก็บตัวสะสมแยกตามกลุ่ม และใช้หน่วยความจำเพิ่มตามขนาดแถวกับจำนวนกลุ่ม หากใช้ ID ที่ไม่ซ้ำเป็นคีย์ จำนวนกลุ่มจะเท่ากับจำนวนแถว

การอ่านแบบสตรีมจะล็อกชนิดเมื่อจบชุดแรก หากพบเลขทศนิยมภายหลังในคอลัมน์ที่ล็อกเป็น Int ระบบแจ้งตำแหน่งข้อมูลที่ไม่ตรงกัน กำหนดชนิดล่วงหน้าได้ เช่น

```tai
sales = scan_csv_as("examples/sales.csv", {"price":"Float64", "category":"String"})
print(sales |> summarize(total = sum(price)))
```

รองรับ Int, Float64 และ String สำหรับคอลัมน์ที่ระบุ ควรใช้ String สำหรับรหัสที่อาจมีศูนย์นำหน้า และ Float64 เมื่อต้องการให้การหารได้ผลทศนิยม ดูผลทดสอบ 50,000 ถึง 5,000,000 แถวใน benchmarks/stream/REPORT.md

## 0.0.14 • DataFrame และการประมวลผลข้อมูล

จากโฟลเดอร์ที่แตก ZIP ลอง `./tai run examples/dataframe.tai examples/sales.csv` หรือบันทึกโค้ดต่อไปนี้เป็นไฟล์ในโฟลเดอร์เดียวกับ tai

```tai
sales = read_csv("examples/sales.csv")
result = sales
    |> select(category, price)
    |> filter(price > 100)
    |> group_by(category)
    |> summarize(total = sum(price), orders = count(), average = mean(price))
    |> arrange(category)
print(result)
print(sum(result.total))
```

ผลรวมคือ 420 ส่งออกด้วย `result |> write_csv("report.csv")` โดยใช้ชื่อไฟล์ใหม่ทุกครั้ง คำสั่งนี้เขียน CSV ตามค่าจริง หากนำข้อมูลจากผู้อื่นไปเปิดในโปรแกรมตารางคำนวณ ให้ตรวจช่องที่โปรแกรมอาจตีความเป็นสูตรก่อน

| คำสั่ง | การใช้งาน |
| --- | --- |
| dataframe({"x": [1, 2], "y": [3, 4]}) | สร้างจาก Dict ชื่อคอลัมน์เรียงตามคีย์ แต่ละคอลัมน์ต้องยาวเท่ากัน |
| nrow(df), ncol(df), names(df) | ดูขนาดและชื่อคอลัมน์ |
| df.price หรือ df["price"] | ดึง Array ใช้ต่อกับ mean, sd, lm หรือฟังก์ชันสถิติอื่น |
| df \|> head(5) | ดู 5 แถวแรก คำสั่ง print(df) แสดงสูงสุด 10 แถว |
| df \|> select(price, qty) | เลือกและจัดลำดับคอลัมน์ |
| df \|> filter(price >= 100) | กรองหนึ่งเงื่อนไขต่อขั้น ใช้ filter ซ้ำสำหรับหลายเงื่อนไข |
| df \|> mutate(total = price * qty) | สร้างคอลัมน์ใหม่จากหนึ่งตัวดำเนินการ + - * / % กับคอลัมน์หรือตัวเลข ใช้ 2.0 เมื่อต้องการหารแบบทศนิยม |
| df \|> group_by(category) | จัดกลุ่มตามหนึ่งหรือหลายคอลัมน์ |
| df \|> summarize(n = count(), low = min(price), high = max(price)) | รองรับ count, min, max, sum, mean หากไม่จัดกลุ่มจะรวมทั้งตาราง |
| df \|> arrange(category, desc(price)) | เรียงตามลำดับคอลัมน์ที่เขียน จากน้อยไปมาก หรือมากไปน้อยเมื่อใส่ desc แถวที่เท่ากันคงลำดับเดิม |

เครื่องหมาย `|>` ส่งผลลัพธ์เป็นอาร์กิวเมนต์แรกของขั้นถัดไป ชื่อคอลัมน์ที่มีช่องว่างให้ใส่เครื่องหมายคำพูด เช่น `df |> select("unit price")` ใน VS Code ใช้ snippet `dfsum` และ `dfnew` หลังติดตั้งส่วนขยายที่แนบมา

read_csv ใช้หัวตาราง UTF-8 และอนุมานชนิดจากข้อมูลแถวแรก รองรับ LF และ CRLF, comma, double quotes และข้อความหลายบรรทัด ช่องตัวเลขว่างหรือปนข้อความภายหลังจะเกิดข้อผิดพลาด ถ้าค่าแรกเป็นข้อความหรือว่างจะเก็บทั้งคอลัมน์เป็นข้อความ รหัสที่ขึ้นต้นด้วยศูนย์ในแถวแรกจะเก็บเป็นข้อความ จำนวนเต็มที่ปนทศนิยมจะถูกแปลงเป็น Float64 ซึ่งอาจสูญเสียความละเอียด ไม่มีการแทนค่าหายแบบ NA อัตโนมัติ

select ใช้คอลัมน์เดิมร่วมกัน filter และ arrange เก็บดัชนีแถว จึงยังอ้างอิงข้อมูลเดิมอยู่ การดึงคอลัมน์จากผลที่กรองหรือเรียงจะสร้างอาร์เรย์ตามลำดับที่เห็น ควรดึงครั้งเดียวก่อนเข้าลูป read_csv โหลดตารางใน RAM ถ้าไฟล์ใหญ่เกินหน่วยความจำ ใช้ csv_rows ตามตัวอย่าง train_csv.tai

รายละเอียดวิธีวัดและผลเทียบ Python กับ R อยู่ใน benchmarks/dataframe/REPORT.md

## 0.0.13 • สถิติและการวิเคราะห์ข้อมูลแบบ R

ใช้ได้ทันทีทั้งใน REPL, tai run และโปรแกรม Native โดยไม่ต้องติดตั้ง R

```tai
x = [0, 1, 2, 3, 4]
y = [1.1, 2.9, 5, 7.1, 8.9]
print(summary(y))
model = lm(x, y)
print(model.slope, model.intercept)
print(predict(model, 5))
```

ลองอ่านข้อมูลจริงด้วย `tai run examples/stats.tai examples/samples.csv` หรือใช้ `./tai` จากโฟลเดอร์ ZIP

| ฟังก์ชัน | ผลลัพธ์ |
| --- | --- |
| mean(x), median(x) | ค่าเฉลี่ยและมัธยฐาน |
| sd(x), variance(x) | ส่วนเบี่ยงเบนมาตรฐานและความแปรปรวนของตัวอย่าง ใช้ตัวหาร n − 1 |
| quantile(x, p) | ควอนไทล์แบบ R type 7 รับความน่าจะเป็น 0 ถึง 1 |
| summary(x) | Dict ที่มี min, q1, median, mean, q3, max |
| zscore(x) | ลบค่าเฉลี่ยและหารด้วยส่วนเบี่ยงเบนมาตรฐานของตัวอย่าง |
| cor(x, y) | สหสัมพันธ์เพียร์สัน |
| lm(x, y) | โมเดลเส้นตรงตัวแปรเดียวแบบกำลังสองน้อยที่สุด เก็บ slope, intercept, n |
| predict(model, x) | ค่าทำนายสำหรับตัวเลขหนึ่งค่า |
| column(rows, name) | อ่านคอลัมน์ตัวเลขตามชื่อจากผล csv_decode ที่มีหัวตาราง |

ข้อมูลคำนวณเป็น Float64 จำนวนเต็มเกินช่วงที่ Float64 แทนได้พอดีอาจเสียความละเอียด โปรแกรมจะรายงานข้อผิดพลาดเมื่อพบช่องตัวเลขว่าง ค่าที่ไม่จำกัด หรือข้อมูลไม่พอ เช่น sd([1]) ใช้ attempt เพื่อรับข้อผิดพลาดได้ ไม่มีการตัดแถวทิ้งอัตโนมัติ ค่า NA ของ R และสูตรหลายตัวแปรยังไม่รองรับ ไฟล์ .R ต้องใช้ R แยกต่างหาก

mean, sd, variance, cor และ lm ใช้หน่วยความจำเสริมคงที่เมื่อมีอาร์เรย์อยู่แล้ว ส่วน median, quantile และ summary ทำสำเนาตัวเลขเพื่อเลือกอันดับโดยไม่แก้ข้อมูลเดิม csv_decode โหลดทั้งไฟล์ สำหรับไฟล์ใหญ่ใช้ csv_rows ตามตัวอย่าง train_csv.tai

ดูข้อมูลทดสอบใน benchmarks/stats และนิยามจาก [R quantile](https://stat.ethz.ch/R-manual/R-devel/library/stats/html/quantile.html) กับ [R sd](https://stat.ethz.ch/R-manual/R-devel/library/stats/html/sd.html)

## 0.0.12 • อาร์เรย์ตัวเลขประหยัดหน่วยความจำ

Tai จัดเก็บชุด Int หรือ Float64 ที่มีชนิดเดียวกันแบบต่อเนื่อง ใช้พื้นที่ข้อมูลตัวเลข 8 ไบต์ต่อสมาชิก ไม่รวมความจุสำรองและส่วนจัดการอาร์เรย์ ผลของ parallel_map และ vadd ใช้พื้นที่เก็บตัวเลขโดยตรง คำสั่ง print ส่งข้อความผ่านบัฟเฟอร์โดยไม่สร้างข้อความของอาร์เรย์ทั้งหมดก่อน

```tai
fn feature(i) = i % 100
scores = parallel_map(0, 10000, feature)
twice = vadd(scores, scores)
print(len(scores), sum(scores), sum(twice))
```

ผลของ parallel_map มีชนิด Array<Int> หากต้องการเก็บข้อความร่วมกับตัวเลข ให้เลือก Array ตอนประกาศตัวแปร เช่น

```tai
var mixed: Array = scores
mixed = set_at(mixed, 0, "start")
print(scores[0], mixed[0])
```

ตัวแปร scores จะยังเก็บค่าเดิม รองรับ escape `\r` สำหรับเขียนข้อความที่มี CRLF เพิ่มเติมแล้ว ดูผลทดสอบเทียบ Rust และ 0.0.11 ที่ benchmarks/vectors/REPORT.md

## 0.0.11 • ละชนิดข้อมูลของพารามิเตอร์ได้

```tai
fn add(a, b) = a + b
fn scale(x, factor: Int) = x * factor
print(add(20, 22))
print(add("Hello ", "Tai"))
print(scale(1.5, 4))
```

เรียก `tai run examples/infer.tai` เพื่อดูตัวอย่างที่ใช้ร่วมกับการเรียกซ้ำและ parallel_map

สำหรับฟังก์ชันที่คืนค่านิพจน์เดียวจากพารามิเตอร์ ค่าคงที่ และตัวดำเนินการพื้นฐาน `tai check` และ `tai build --native` จะวิเคราะห์ผลลัพธ์ตามชนิดข้อมูลของแต่ละจุดเรียก เช่น `x: Bool = add(1, 2)` จะตรวจพบข้อผิดพลาดได้ก่อนรัน ฟังก์ชันคณิตศาสตร์จำนวนเต็มที่เข้าเงื่อนไขจะมีโค้ดเฉพาะสำหรับ Int รวมถึงบางกรณีที่เรียกตัวเอง

ถ้าข้อมูลมาจากภายนอกหรือฟังก์ชันมีหลายขั้นตอนจนระบุชนิดล่วงหน้าไม่ได้ Tai จะตรวจค่าขณะรัน คำสั่ง `tai run` ตรวจตามเส้นทางที่รันจริง หากต้องการกำหนดสัญญาของ API ให้เขียนชนิดพารามิเตอร์และผลลัพธ์ เช่น `fn double(x: Int) -> Int = x * 2`

## 0.0.10 • ฟังก์ชันบรรทัดเดียว

ใช้ `=` ตามด้วยนิพจน์เพื่อคืนค่าทันที สำหรับงานหลายขั้นตอนยังใช้วงเล็บปีกกาและ return ได้ตามเดิม

```tai
fn double(x: Int) -> Int = x * 2
fn price(qty: Int, unit: Int) = qty * unit
print(double(21))
print(price(3, 50))
```

ลองด้วย `tai run examples/short.tai`

### ลดต้นทุนการเรียกฟังก์ชันจำนวนเต็ม

เมื่อใช้ `tai build --native` ฟังก์ชันที่รับและคืนค่า Int ใช้เฉพาะ return, if เปรียบเทียบจำนวนเต็ม, คณิตศาสตร์จำนวนเต็ม และการเรียกตัวเอง จะใช้รหัสข้อผิดพลาดขนาดเล็กภายในและสร้างข้อความเมื่อส่งข้อผิดพลาดกลับสู่ผู้เรียก ยังตรวจเลขล้น การหารด้วยศูนย์ และความลึก 128 ชั้นตามเดิม ฟังก์ชันที่ใช้คำสั่งอื่นยังคอมไพล์ผ่านเส้นทางปกติ

ดูผลทดสอบที่ `benchmarks/calls` หรือรัน `python3 benchmarks/calls/compare.py ./tai` จากโฟลเดอร์ ZIP เพื่อวัดเทียบกับ Rust บนเครื่องของคุณ สคริปต์จะเขียนทับ raw.csv ในโฟลเดอร์ดังกล่าว

## 0.0.9 • สร้างโปรเจกต์และใช้ไลบรารีในเครื่อง

จากโฟลเดอร์ที่แตก ZIP บน Mac Apple Silicon ให้ใช้คำสั่งต่อไปนี้ หากติดตั้งคำสั่ง tai แล้ว ใช้ tai แทน "$cli" ได้ การ build แบบ --native ต้องมี rustc ใน PATH

```sh
cli="$PWD/tai"
"$cli" new numbers --lib
"$cli" new demo
cd demo
"$cli" add ../numbers
printf 'import numbers\nassert_eq(numbers_double(5),10)\n' > tests/test_numbers.tai
"$cli" list
"$cli" check
"$cli" test
"$cli" run
"$cli" build --native --release
./build/release/demo
```

แก้โปรแกรมที่ `src/main.tai` และเขียนฟังก์ชันที่ `src/lib.tai` คำสั่ง `tai test` รันไฟล์ `tests/*.tai` แยกกัน ใช้ `assert(condition)` และ `assert_eq(actual, expected)` ได้

เก็บ `tai.toml` และ `tai.lock` ใน Git ด้วยกัน รุ่นนี้รองรับแพ็กเกจในเครื่องเท่านั้น ต้องมีโฟลเดอร์ที่อ้างถึงบนเครื่องปลายทางด้วย โดยใช้ tai vendor ได้ตั้งแต่ 0.0.28 ล็อกบันทึกเวอร์ชันและ SHA-256 ของ manifest กับไฟล์ .tai และ .nora ใน src ชั้นแรกของแพ็กเกจที่พึ่งพาทั้งทางตรงและทางอ้อม เมื่อแก้ไลบรารี ให้ตรวจการเปลี่ยนแปลงก่อนใช้ `tai lock` ที่โปรเจกต์หลัก หากเลิกใช้ ให้ลบ import และเรียก `tai remove numbers`

บรรทัด `tai = "0.2"` ใน `[package]` บอกรุ่นภาษาต่ำสุดที่แพ็กเกจต้องใช้ `tai new` ใส่ให้เอง ถ้าเครื่องมี Tai เก่ากว่า คำสั่งจะหยุดและบอกรุ่นที่ต้องใช้ เขียนเลขสองส่วน เช่น `"1.0"` แพ็กเกจที่ไม่มีบรรทัดนี้ใช้ได้กับ Tai ทุกรุ่น

เมื่อบิลด์โปรเจกต์เดิมซ้ำแล้วขึ้น `fresh` ระบบตรวจสอบโค้ดที่สร้าง เวอร์ชันเครื่องมือ โหมดบิลด์ และไฟล์โปรแกรมแล้วจึงใช้ผลเดิม ดูวิธีวัดเวลาใน benchmarks/build

## พัฒนาตัวรันด้วย Rust

```sh
cargo test
cargo run -- run main.tai
cargo install --path . --offline
```

คำสั่งสุดท้ายติดตั้งตัวรันลงใน Cargo bin ใช้ cargo uninstall tai เพื่อถอนการติดตั้ง

## เพิ่มใน 0.0.2

ลอง `tai run examples/math.tai` และ `tai bench benchmarks/matrix.tai`

- ตัวเลข 1.5 หรือ 2e-3 เป็น Float64 ใช้ f32(x) และ f64(x) แปลงค่า เมื่อผสม Float32 กับ Int ผลลัพธ์เป็น Float32 ถ้ามี Float64 จะได้ Float64 คำนวณผ่าน f64 ก่อนปัดผล Float32 จึงอาจเสียความแม่นยำเมื่อผสมกับจำนวนเต็มเกิน 2^53
- sqrt, sin, cos, abs, exp, log (ฐาน e), pow คืน Float64 ฟังก์ชันตรีโกณใช้เรเดียน
- while, !, && และ || ใช้ Bool และหยุดประเมินเมื่อรู้ผล
- seed(42) กำหนดลำดับ random() ช่วง [0,1) ค่า seed เริ่มต้น 0 ใช้สำหรับการจำลอง
- dot(a,b), vadd(a,b) ใช้ Array ตัวเลขขนาดเท่ากัน sum(a) รวม Array หรือ Matrix
- matrix([[1,2],[3,4]]) แปลง Array สองมิติเป็น Matrix แบบ Float32 เรียงข้อมูลตามแถว zeros(rows,cols), fill(rows,cols,value) สร้างโดยตรง จำกัด 67,108,864 ค่าต่อเมทริกซ์ ใช้ matmul(a,b) คูณ และ at(a,row,col) อ่านเริ่มที่ 0
- clock_ms() ใช้จับเวลาตั้งแต่เรียกครั้งแรกใน VM เดียวกัน
- tai bench FILE.tai อ่านและ parse ครั้งเดียว แล้วรันไฟล์จริง 10 ครั้งใน VM ใหม่ทุกครั้ง รวมเวลาคำสั่ง print ในไฟล์ ตัดครั้งแรกออกและรายงานมัธยฐาน 9 ครั้ง ใช้เฉพาะไฟล์ที่ต้องการรันซ้ำ
- ส่วนขยาย VS Code อยู่ใน editors/vscode/tai.vsix ใช้สำหรับแสดงสีไวยากรณ์
- ดูผลเปรียบเทียบใน [benchmarks/REPORT.md](benchmarks/REPORT.md)

## เพิ่มใน 0.0.3

ลอง `tai run examples/shop.tai` และดู [ผลทดสอบเทียบ Python](benchmarks/v3/REPORT.md)

```tai
import models
tea = Item("ชา", 45)
var cart: Dict = {"ชา": 2}
cart = put(cart, "กาแฟ", 1)
print(tea.name, cost(tea, cart[tea.name]))
```

- import models หรือ use models โหลด models.tai จากโฟลเดอร์เดียวกับไฟล์ที่ import ใช้ในไฟล์ run และ bench เท่านั้น รองรับ import ต่อกันและโหลดครั้งเดียว ป้องกันวงจร โมดูลมีเฉพาะ fn, struct และ import ชื่อรวมกันในขอบเขตเดียว ให้ประกาศก่อนเรียก
- struct Item { name: String, price: Int } รับค่าตามลำดับฟิลด์ ตรวจชนิดตอนสร้าง อ่านด้วยจุด ฟิลด์แก้ไขโดยตรงไม่ได้
- Dict ใช้คีย์ String อ่านด้วย d["key"] ตรวจด้วย has(d,"key") และนับด้วย len(d) คำสั่ง put คืนค่าใหม่และรักษาสำเนาเดิมไว้เมื่อยังมีผู้ใช้งาน
- ตัวรันเร่งลูปจำนวนเต็มที่มีคำสั่ง += หรือ -= เดียว และฟังก์ชัน Int ไป Int ที่มีนิพจน์เลขคณิตแบบไม่มีผลข้างเคียง รองรับเงื่อนไข <= ที่คืนค่าทันที รูปแบบอื่นใช้ตัวแปลปกติ
- การคูณ Matrix และ Tensor บนชิปที่มี fused multiply-add (ARM64 และ x86-64 ที่มี FMA) ปัดเศษครั้งเดียวต่อการคูณและบวก จึงอาจต่างจากชิปอื่นในหลักสุดท้าย

## 0.0.4 และรุ่นถัดมา • macOS Apple Silicon preview

ใช้ tai จาก PATH หรือเปลี่ยนเป็น ./tai ในชุดไบนารี คำสั่ง check และ run ใช้ได้ทันที การ build แบบ --native ต้องมี rustc รุ่นที่รองรับ Rust 2024 และตัวเชื่อมโยงของ macOS ทดสอบด้วย Rust 1.100.1 บน macOS 26.6.2

```sh
tai check examples/shop.tai
tai run examples/shop.tai
tai build examples/shop.tai --native --release -o shop
./shop
```

- check ตรวจโค้ดโดยไม่รัน ตรวจชนิดข้อมูลที่ทราบ ชื่อ ตัวแปรที่เปลี่ยนไม่ได้ จำนวนอาร์กิวเมนต์ ฟิลด์ และเส้นทาง return รองรับการอนุมานจากนิพจน์ ข้อมูลจาก Dict, Array ทั่วไป และผลลัพธ์ฟังก์ชันที่ไม่ได้ระบุชนิดยังอาจต้องตรวจตอนรัน
- build --native ใช้การตรวจเดียวกัน แปลงโครงสร้างโปรแกรมเป็น Rust แล้วเรียก rustc โดยไม่ต้องมี Cargo project สำหรับผู้เขียน Tai การคอมไพล์ไม่ได้บรรจุซอร์ส .tai เพื่อแปลตอนเปิดโปรแกรม โปรแกรมปลายทางใช้ได้เองบนระบบที่เข้ากันได้
- หากไม่ระบุ -o โปรแกรมจะอยู่ข้างต้นฉบับโดยตัดนามสกุลออก เลือกไฟล์ใหม่เสมอ ตัวสร้างจะปฏิเสธการเขียนทับ เมื่อเลือก --native ให้เพิ่ม --release สำหรับการวัดประสิทธิภาพ
- โปรแกรมที่ผ่าน run อาจไม่ผ่าน check หากมีโค้ดที่ผิดในสาขาที่ไม่ได้เรียกใช้ กำหนดชนิดและประกาศฟังก์ชันที่อ้างถึงก่อนใช้ในฟังก์ชันอื่น
- รุ่นนี้ยังไม่รับรองความเข้ากันได้ของ API ข้ามเวอร์ชัน การตรวจสอบไม่ใช่ sandbox อย่ารันหรือ build โค้ดที่ไม่ไว้ใจ ข้อความผิดพลาดของ Native ยังไม่มีเลขบรรทัดต้นฉบับครบทุกกรณี

ดูผลการวัดใน benchmarks/native/summary.csv ในโปรเจกต์ต้นฉบับ

## 0.0.5 • Typed collections และการใช้หน่วยความจำร่วมกัน

```tai
var scores: Array<Int> = [10, 20]
before = scores
scores = push(scores, 30)
scores = set_at(scores, 0, 15)
var counts: Dict<Int> = {"today": 1}
counts = put(counts, "today", counts.today + 1)
print(before, scores, counts.today)
```

ผลที่ได้คือ `[10, 20] [15, 20, 30] 2` ดูตัวอย่างเต็มที่ examples/collections.tai

- Array<T> กำหนดชนิดสมาชิก และ Dict<T> กำหนดชนิดค่า คีย์เป็น String รองรับพารามิเตอร์ชนิดหนึ่งระดับ เช่น Array<Item> หากต้องการเก็บหลายชนิดใช้ Array หรือ Dict แบบเดิม
- push คืน Array ที่ต่อท้ายด้วยค่าใหม่ set_at คืน Array ที่แทนค่า ณ ดัชนีเดิม เริ่มที่ 0 ดัชนีเกินขอบเขตจะรายงานข้อผิดพลาด
- การเขียนกลับตัวเดิม เช่น scores = push(scores, 30) หรือ text += "abc" ใช้พื้นที่เดิมได้เมื่อไม่มีตัวแปรอื่นอ้างอิง ถ้ายังมีสำเนาจะคัดลอกก่อนเขียน การเก็บภาพข้อมูลเดิมไว้หลายชุดยังใช้ RAM เพิ่มขึ้น
- check ตรวจชนิดที่ทราบได้ก่อนรัน การส่งคอลเลกชันที่ระบุชนิดข้ามขอบเขตฟังก์ชันอาจตรวจสมาชิกทุกตัวเมื่อรัน ข้อมูลแบบไดนามิกยังมีข้อผิดพลาดภายหลังได้
- จำกัดความลึกการซ้อนไวยากรณ์รวม 64 ชั้นและจำกัดจำนวนตัวดำเนินการต่อสายของนิพจน์ ควรแบ่งนิพจน์ยาวออกเป็นตัวแปรย่อย
- ดูผลการวัดใน benchmarks/memory/REPORT.md รุ่นนี้เป็น Developer Preview สำหรับโค้ดที่ไว้ใจได้ ยังไม่มีการรับรองจาก Apple สำหรับการเผยแพร่ทั่วไป

## 0.0.6 • ลูปตัวเลขและตัวอย่างการฝึกโมเดล

```sh
tai check examples/regression.tai
tai run examples/regression.tai
tai build examples/regression.tai --native --release -o regression
./regression
```

โปรแกรมตัวอย่างฝึกสมการเส้นตรงจากข้อมูล 5 จุดด้วย Batch Gradient Descent ใช้สูตรอนุพันธ์ที่เขียนใน Tai และคำนวณค่ารวมของข้อมูลก่อนเริ่มฝึกเพื่อลดการอ่านซ้ำ ค่า MSE ที่รายงานวัดบนข้อมูลฝึกเท่านั้น

- ลูป for ที่มีการคำนวณ Int หรือ Float64 หลายคำสั่งใช้ตัวแทนโค้ดกลาง (IR) แบบรีจิสเตอร์ร่วมกันระหว่างตัวรันและตัวสร้าง Native มีการคำนวณค่าคงที่และตัดคำสั่งที่ไม่จำเป็นเมื่อปลอดภัย
- โหมด run ใช้ IR นี้เมื่อช่วงลูปยาวอย่างน้อย 32 รอบและไม่เข้าเงื่อนไขตัวเร่งจำนวนเต็มเดิม ถ้าการคำนวณล้มเหลวจะย้อนกลับไปใช้ตัวแปลปกติเพื่อรายงานตำแหน่งข้อผิดพลาด
- ลูปที่มีการเรียกฟังก์ชัน เงื่อนไข การเข้าถึง Array หรือการผสมชนิดในนิพจน์เดียวใช้เส้นทางเดิม ขอบเขตการเร่งความเร็วจึงขึ้นอยู่กับโค้ด
- ผลบน Apple M5 และวิธีทำซ้ำอยู่ใน benchmarks/ir/REPORT.md

## 0.0.7 • ไฟล์ ข้อมูล และการจัดการข้อผิดพลาด

รันจากโฟลเดอร์ที่มี examples โดยใช้ ./tai แทน tai หากเปิดจาก ZIP

```sh
tai run examples/train_csv.tai examples/samples.csv model.json
tai run examples/predict.tai model.json 5
tai build examples/predict.tai --native --release -o predict
./predict model.json 5
```

ตัวอย่างใช้ Batch Gradient Descent กับข้อมูลห้าแถว มีคอลัมน์ x และ y เป็นตัวเลขและข้ามคอลัมน์อื่น บันทึกน้ำหนัก ค่าคงที่ และจำนวนตัวอย่างไปยังไฟล์ใหม่ ผลคาดการณ์ใกล้ 10.94 ตัวอย่างนี้ออกแบบสำหรับข้อมูลขนาดและสเกลใกล้เคียงไฟล์ตัวอย่าง ไม่รับประกันการลู่เข้าสำหรับข้อมูลทั่วไป

- args() ให้รายการอาร์กิวเมนต์หลังชื่อไฟล์ ใช้พาธสัมพัทธ์จากไดเรกทอรีทำงานของโปรเซส
- read_text(path) อ่าน UTF-8 ทั้งไฟล์ write_text(path, text) สร้างไฟล์ใหม่เท่านั้น หากมีอยู่แล้วให้ใช้ชื่ออื่น เมื่อเขียนล้มเหลวกลางทางอาจเหลือไฟล์บางส่วน
- for row in csv_rows(path) อ่านทีละระเบียน แต่ละแถวเป็น Array<String> รวมแถวหัวตาราง ใช้หน่วยความจำตามขนาดระเบียนและข้อมูลที่โค้ดเลือกเก็บไว้ รองรับ UTF-8 BOM จุลภาค เครื่องหมายคำพูดซ้อน และหลายบรรทัดภายในช่อง
- จัดไฟล์ด้วย list_files, copy_file, move_file และเรียกโปรแกรมอื่นด้วย run ดู[คู่มือภาษา](LANGUAGE-TH.md#ไฟล์และโฟลเดอร์) และ[ตัวอย่างจัดไฟล์](examples/organize.tai)
- csv_decode(text) โหลดทุกแถวลงหน่วยความจำ csv_encode(rows) สร้างข้อความ CSV ปิดท้ายแถวด้วย CRLF ช่องที่เริ่มด้วยเครื่องหมายสูตรจะถูกเก็บตามต้นฉบับ ควรตรวจข้อมูลก่อนเปิดในโปรแกรมตารางคำนวณ
- json_decode(text) และ json_encode(value) รองรับ Dict, Array, String, Bool, Int และทศนิยมจำกัดที่เป็นจำนวนจริง JSON null แทนด้วย Unit ทศนิยมอ่านกลับเป็น Float64 โครงสร้าง Struct เขียนเป็นวัตถุ JSON และอ่านกลับเป็น Dict ปฏิเสธคีย์ซ้ำ จำนวนเต็มนอกช่วง i64 และข้อมูลที่ซ้อนลึกเกิน 64 ชั้น
- trim, upper, lower, split, join, contains, str, parse_int, parse_float ใช้จัดการข้อความและแปลงตัวเลข
- ใช้ for item in items กับ Array ทุกชนิดได้แล้ว

```tai
loaded = attempt(json_decode(read_text("model.json")))
if loaded.ok {
    print(loaded.value.weight)
} else {
    print(loaded.error)
}
```

attempt(expr) จับข้อผิดพลาดขณะประเมินนิพจน์และคืน Dict มีฟิลด์ ok, value และ error โดย error เป็นสาเหตุอย่างเดียว ไม่มีเลขบรรทัด และเหมือนกันทุกวิธีรัน คำสั่ง fail(message) ส่งข้อผิดพลาดเองได้ การเขียนไฟล์หรือผลข้างเคียงก่อนเกิดข้อผิดพลาดจะไม่ถูกย้อนกลับ ตัวตรวจชนิดยังทำงานก่อน build ตามเดิม ใช้งานกับโค้ดที่ไว้ใจได้เพราะโปรแกรมเข้าถึงไฟล์ตามสิทธิ์ของผู้เรียก tai bench เรียกโปรแกรมซ้ำจึงไม่เหมาะกับงานที่เขียนไฟล์

## 0.0.8 • การทำงานขนานบน CPU

```sh
tai run examples/parallel.tai
tai run examples/background.tai
tai build examples/parallel.tai --native --release -o demo
./demo
```

- cpu_count() ให้จำนวน CPU เชิงตรรกะที่ระบบรายงาน workers() ให้เพดานงานคำนวณพร้อมกัน set_workers(1) บังคับทีละงาน set_workers(0) กลับโหมดอัตโนมัติ ค่าอื่นเลือกได้ถึง cpu_count() การแบ่งงานไม่ใช่การจองคอร์จริง
- matmul แบ่งแถวผลลัพธ์ให้หลายงานโดยไม่แชร์พื้นที่เขียน ใช้ Grand Central Dispatch บน macOS โหมดอัตโนมัติของแกนคำนวณ Tai ใช้หนึ่งงานเมื่อจำนวนการคูณต่ำกว่า 8 ล้าน สูงสุด 4 งานเมื่อต่ำกว่า 32 ล้าน และสูงสุด 8 งานเมื่อใหญ่กว่านั้น
- parallel_map(start, end, fnName) รับฟังก์ชัน Int ไป Int ประกาศชนิดครบ มีเฉพาะการคำนวณเลขและตัวแปรภายใน คืนผลด้วย return บรรทัดสุดท้าย ห้ามเรียกฟังก์ชันอื่น เข้าถึงตัวแปรภายนอก หรือทำ I/O ผลเรียงตามดัชนี ไม่รวม end หากล้มเหลวจะแจ้งดัชนีแรกที่ผิด จำกัด 8,388,608 ค่า และใช้หน่วยความจำตามจำนวนผลลัพธ์ โหมดอัตโนมัติใช้หนึ่งงานเมื่อมีน้อยกว่า 4096 ค่า
- read_async(path) เริ่มอ่านไฟล์ปกติ UTF-8 ทั้งไฟล์ในเธรดเบื้องหลัง await_text(task) รอและรับค่าครั้งเดียว แม้มีหลายสำเนาของ task รองรับงานอ่านที่ยังไม่ได้รับผลสูงสุด 8 งาน แยกจาก set_workers การปล่อยตัวอ้างอิงสุดท้ายรอให้อ่านจบด้วย ควรใช้ attempt(await_text(task)) เมื่อต้องจัดการข้อผิดพลาด
- ดูผลเปรียบเทียบที่ benchmarks/parallel/REPORT.md
