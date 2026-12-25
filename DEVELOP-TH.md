# คู่มือพัฒนา Tai จาก v0.1.0 Alpha ไปสู่ v1.0.0

เป้าหมายคือผู้ใช้ติดตั้งเองได้ เขียนโค้ดน้อย ได้ผลตรงกันทั้ง Interpreter และ Native และตรวจสอบความเร็วกับหน่วยความจำซ้ำได้ แผนนี้เสนอให้รับรอง Mac Apple Silicon ก่อน และเก็บขอบเขต AI, DataFrame, Web และ Native App ไว้ครบ รุ่น 0.0.30 ยังเป็น Developer Preview

## 1. เปิดงานในแต่ละวัน

เปิด Terminal ด้วย Command + Space พิมพ์ Terminal แล้วกด Enter คัดลอกคำสั่งทีละกล่อง หากแตกไฟล์ซอร์สไว้ที่อื่นให้เปลี่ยนบรรทัด cd เป็นโฟลเดอร์ที่มี Cargo.toml

```sh
cd "$HOME/Documents/Tai"
pwd
ls Cargo.toml Cargo.lock src/main.rs scripts/dev.sh
open -a "Visual Studio Code" .
bash scripts/dev.sh doctor
```

เครื่องเดิมตรวจพบ Darwin arm64, Rust 1.100.1, Cargo 1.100.1, Python 3.9.6 และ Apple clang ใน Xcode เลขเหล่านี้เป็นสภาพเครื่องที่ทดสอบ ไม่ได้กำหนดขั้นต่ำ หากขาด clang ให้ติดตั้ง Command Line Tools ด้วย `xcode-select --install` หากขาด Rust ให้ติดตั้งจาก [rustup](https://rustup.rs/) แล้วเปิด Terminal ใหม่

- `tai` เป็นรุ่นที่ติดตั้งใน PATH ใช้เขียนโปรแกรมประจำวัน
- `./target/debug/tai` เป็นรุ่นทดลองล่าสุดหลัง build ในโฟลเดอร์นี้ ใช้ตรวจการแก้ไข
- `./target/release/tai` เป็นรุ่นปรับประสิทธิภาพล่าสุด ใช้วัดความเร็วและสร้างแพ็กเกจ
- `cargo test` ทดสอบตัวภาษา Rust ส่วน `tai test` ทดสอบโปรเจกต์แอปที่สร้างด้วย Tai

## 2. เก็บจุดย้อนกลับก่อนแก้

โฟลเดอร์ Documents/Tai เป็น Git repository แล้ว ตรวจสาขาและงานที่ยังไม่ได้บันทึกก่อนแก้

```sh
git status --short --branch
git log -1 --oneline
git diff --stat
```

เมื่อจะเก็บซอร์ส ให้รวม templates และ examples เพราะตัวสร้างโปรเจกต์ฝังทั้งแม่แบบ Studio และ points.csv ตอนคอมไพล์ เก็บ .env ฐานข้อมูลที่มีข้อมูลส่วนตัว และ target ไว้นอก Git

## 3. วัดสภาพเริ่มต้นและทดลองใช้

```sh
bash scripts/dev.sh quick
cargo build --release --locked
./target/release/tai -V
./target/release/tai run examples/dashboard.tai
```

quick ตรวจรูปแบบ Clippy ยูนิตเทสต์ สร้าง CLI แบบ debug ตรวจ dashboard แล้วรัน Fibonacci เลขสุดท้ายควรเป็น 377 ที่ฐาน 0.0.26 มี 15 ยูนิตเทสต์ คำสั่งสุดท้ายจะรอให้เบราว์เซอร์เชื่อมต่อ เปิด http://127.0.0.1:8082/ ป้อน 3, 1, 2 แล้วกดคำนวณ ค่าเฉลี่ยและมัธยฐานต้องเป็น 2 กด Ctrl+C ใน Terminal เพื่อหยุด

หากต้องการลองแก้ตัวอย่างโดยไม่แตะไฟล์เดิม ให้คัดลอกเพียงครั้งแรก

```sh
cp -n examples/dashboard.tai my-dashboard.tai
open -a "Visual Studio Code" my-dashboard.tai
```

เปลี่ยนหัวเรื่องใน element("h1", ...) และเปลี่ยนเลขพอร์ตบรรทัดสุดท้ายเป็น 8090 บันทึกด้วย Command + S แล้วทดสอบ

```sh
./target/debug/tai check my-dashboard.tai
./target/debug/tai run my-dashboard.tai
```

เปิด http://127.0.0.1:8090/ ตรวจหัวเรื่อง กด Ctrl+C แล้วสร้างโปรแกรมแยกในโฟลเดอร์ชั่วคราว

```sh
demo_dir=$(mktemp -d)
./target/release/tai build my-dashboard.tai --native --release -o "$demo_dir/dashboard"
"$demo_dir/dashboard"
```

ใช้ข้อมูลชุดเดิมเพื่อยืนยันว่าค่าทั้งหกเหมือนกัน หยุดด้วย Ctrl+C การเปลี่ยนไฟล์ .tai ไม่ต้อง build ตัวภาษา Rust ใหม่ แต่ต้องเริ่มเซิร์ฟเวอร์ใหม่

## 4. ถ้าจะพัฒนาตัวภาษาให้แก้ตรงไหน

| งาน | ไฟล์ที่ควรเปิด | สิ่งที่ตรวจคู่กัน |
|---|---|---|
| ไวยากรณ์และตัวแยกคำ | src/parser.rs | src/fmt.rs, tests/cli.rs |
| Interpreter และค่าขณะรัน | src/main.rs, src/values.rs | การเช็กชนิด ตัวแปร และข้อผิดพลาด |
| ตรวจชื่อ ชนิด และจำนวนอาร์กิวเมนต์ก่อนรัน | src/check.rs | tests/cases/bad ต้องได้ข้อความเดิม |
| โค้ดเครื่องของลูปตัวเลข | src/jit.rs และ `Plan` ใน src/ir.rs, `Pure` ใน src/fast.rs | tests/jit.rs และรันเทสต์ทั้งหมดซ้ำด้วย `TAI_JIT=always` |
| โค้ดเครื่องของค่าทุกชนิด | src/code.rs หาชนิดของทุกค่า, src/moves.rs หาค่าที่ไม่มีใครอ่านอีก, src/emit.rs สร้างโค้ด (src/emit/loose.rs สำหรับค่าที่รู้ชนิดตอนรัน), src/support.rs ฟังก์ชันที่โค้ดเรียก, src/hot.rs เลือกว่าจะสร้างเมื่อไร | src/hot/tests.rs เทียบกับ Interpreter ด้วยโปรแกรมที่เขียนเองและโปรแกรมสุ่ม |
| สร้าง Native | src/rust.rs เขียนโค้ด Rust จากชนิดที่ src/code.rs หาได้, src/typed_runtime.rs และ src/typed_values.rs เป็นฟังก์ชันที่โค้ดนั้นเรียก, src/compiler.rs ประกอบไฟล์ เรียก rustc และเก็บ cache | src/rust/tests.rs, tests/modes.rs |
| ฟังก์ชันจัดการไฟล์ JSON CSV | src/data.rs | tests/data.rs |
| ไฟล์ โฟลเดอร์ และการเรียกโปรแกรมอื่น | src/files.rs, src/process.rs | tests/files.rs, tests/cases.rs |
| DataFrame และสถิติ | src/frame.rs, src/stats.rs | tests/frame.rs, tests/join.rs, tests/stats.rs |
| AI และ GPU | src/tensor.rs, src/autograd.rs, src/nn.rs, src/metal.rs, src/metal.m | scripts/check_tensor.py, check_autograd.py, check_network.py, check_metal.py |
| SQLite และ DataFrame จากฐานข้อมูล | src/sqlite.rs | tests/sqlite.rs, scripts/check_sqlite.py |
| Native UI บน Mac | src/ui.rs, src/ui.m, build.rs, src/compiler.rs | scripts/check_ui.py |
| หน้าต่างแบบเบราว์เซอร์ (Linux/Windows และ TAI_WINDOW=browser) | src/ui.rs (โมดูล browser), src/ui/page.html, app.js, app.css | tests/browser.rs, tests/window.rs |
| ตรวจ Linux/Windows จากเครื่องอื่น | scripts/check_targets.sh, .github/workflows/ci.yml | รัน `bash scripts/check_targets.sh` ก่อนส่งงาน |
| HTTP และ HTML | src/web.rs, src/html.rs | scripts/check_web.py, scripts/check_html.py |
| โมดูล แพ็กเกจ และ CLI | src/modules.rs, src/project.rs, src/main.rs | tests/project.rs |
| คำแนะนำโค้ดใน VS Code | src/editor.rs, src/lsp.rs, editors/vscode/extension | tests/editor.rs, scripts/check_lsp.py |
| เครื่องมือสร้างรุ่น | Cargo.toml, Cargo.lock, build.rs, scripts/release_mac.sh, scripts/package.py, .github/workflows/packages.yml | ติดตั้งและใช้งานจาก ZIP จริง |

ดูการเชื่อมฟังก์ชันใหม่ตั้งแต่ต้นจนจบโดยค้นหา `html::known`, `html::signature`, `uses_html` และ `include_str!("html.rs")` ด้วย Command + Shift + F ใน VS Code

## 5. ฐานข้อมูล Native UI และการเริ่มงาน v0.1.0

v0.0.26 เพิ่ม db_open, db_execute, db_many, db_query, db_frame, db_begin, db_commit, db_rollback และ db_close ใช้ SQLite ของระบบบน Mac ผ่าน src/sqlite.rs โปรแกรม Native ที่ไม่ใช้ฐานข้อมูลไม่ต้องลิงก์ SQLite ดูตัวอย่างใน README.md และตรวจซ้ำด้วยคำสั่งเหล่านี้

```sh
cargo test --locked --test sqlite
cargo build --release --locked
./target/release/tai run examples/sqlite.tai
python3 scripts/check_sqlite.py ./target/release/tai
tmp=$(mktemp -d)
./target/release/tai run examples/history.tai "$tmp/history.sqlite"
```

เปิด http://127.0.0.1:8083/ ทดสอบบันทึก 3, 1, 2 ปิดด้วย Ctrl+C และใช้คำสั่งสุดท้ายซ้ำใน Terminal เดิม ผลต้องมีค่าเฉลี่ย 2 และค้นหาด้วยเลข 3 ได้ ตัวอย่างใช้ฐานข้อมูลโดยตรง ยังไม่มี ORM

### v0.0.27 ทดสอบ Native App บน Mac

```sh
cargo build --release --locked
python3 scripts/check_ui.py ./target/release/tai
tmp=$(mktemp -d)
./target/release/tai build examples/desktop.tai --native --release --app -o "$tmp/Tai Data Studio.app"
codesign --verify --strict "$tmp/Tai Data Studio.app"
"$tmp/Tai Data Studio.app/Contents/MacOS/TaiApp" "$tmp/history.sqlite"
```

ป้อน 3, 1, 2 กด Enter ตรวจว่าค่าเฉลี่ยเป็น 2 ป้อน 12, 18, 24 เลือกคำนวณและบันทึก ค้นหา 18 แล้วเลือกแถวที่ค่าเฉลี่ยเป็น 18 ก่อนลบ ปิดหน้าต่างแล้วรันคำสั่งสุดท้ายซ้ำ ต้องพบเฉพาะแถวแรก ตรวจข้ามโหมดด้วย `./target/release/tai run examples/desktop.tai "$tmp/history.sqlite"` และตรวจจากเว็บด้วย `./target/release/tai run examples/history.tai "$tmp/history.sqlite"` ที่พอร์ต 8083

- src/ui.rs ตรวจชนิด config แปลงข้อมูลแสดงผลและส่ง event ให้ handler ใน Tai แยก state ออกจากค่าที่ส่งให้ AppKit
- src/ui.m โหลด AppKit เมื่อเปิดหน้าต่าง ควบคุมปุ่ม ตาราง และวงรอบเหตุการณ์บน main thread ทดสอบปิดหน้าต่างและการคืนทรัพยากรหลังเกิดข้อผิดพลาดทุกครั้งที่แก้
- build.rs สร้าง tai-ui.o และ src/compiler.rs เลือกฝังเฉพาะงาน UI สร้าง Contents/Info.plist แล้วลงนามแบบ ad hoc สำหรับเครื่องทดสอบ รุ่นนี้ยังไม่รองรับการเผยแพร่ที่ผ่าน Notarization
- ตรวจวัดด้วย benchmarks/ui/compare.py ในสำเนา โดยส่งพาธ CLI รุ่นใหม่และรุ่นเดิมตามลำดับ อย่าแปลเวลาทั้งโปรเซสของ window_test เป็นเวลาเปิดหน้าต่างจริง

### v0.0.28 ทดสอบแพ็กเกจออฟไลน์

เริ่มจากรากโปรเจกต์ Tai ใช้ Rust สำหรับการสร้าง Native

```sh
(
cd examples/packages/report || exit 1
set -e
tai tree
tai lock --check
tmp=$(mktemp -d)
tai vendor "$tmp/offline"
cd "$tmp/offline"
tai test
tai run
tai build --native --release
./build/release/report
)
```

ทั้งสองวิธีต้องได้ “ค่าเฉลี่ยจาก 3 ค่า = 18” ตรวจกรณีย้ายโฟลเดอร์และแก้ซอร์สหลังล็อกด้วย python3 scripts/check_packages.py target/release/tai คัดลอกไฟล์ข้อมูลแยกเองหากแอปต้องใช้ CSV หรือฐานข้อมูล

### v0.0.29 ทดสอบ Compiler และ DataFrame

เก็บไบนารีเดิมไว้ก่อน rebuild แล้วใช้คำสั่งด้านล่างจากรากโปรเจกต์ แทน OLD_TAI ด้วยพาธไปยังรุ่นเดิม รันในสำเนาโปรเจกต์เมื่ออยากเก็บ CSV ต้นฉบับไว้

```sh
cargo build --release --locked
python3 benchmarks/compiler/build.py target/release/tai OLD_TAI
python3 benchmarks/compiler/startup.py target/release/tai OLD_TAI
python3 benchmarks/views/check.py target/release/tai
python3 benchmarks/views/compare.py target/release/tai OLD_TAI Rscript
```

ตรวจทั้ง scalar_runtime.rs และ values.rs ทั้งสองใช้ output.rs ร่วมกัน เวลา build ซ้ำยังเกิน 20 ms ในชุดวัดเดิม เก็บการตรวจ compiler และ hash ผลลัพธ์ไว้ระหว่างปรับปรุง

### v0.0.30 ตรวจการฝึกโมเดล

1. เก็บฐานเวลาและ RAM ของการฝึกโมเดลเล็กและใหญ่ ตั้ง seed ใช้ข้อมูลชุดเดียวกัน ตรวจ gradient และค่าพารามิเตอร์หลังอัปเดตด้วย NumPy
2. แยกวัดการเตรียมข้อมูล การคูณเมทริกซ์ การส่งข้อมูลเข้า Metal และการคำนวณ gradient
3. ลดจุดที่มีการจองบัฟเฟอร์ซ้ำ ทดสอบกรณี batch สุดท้ายไม่เต็มและการรันเมื่อกำหนด TAI_DISABLE_METAL=1
4. ตรวจการบันทึกและโหลดโมเดลข้าม Interpreter และ Native แล้ววัดซ้ำด้วย scripts/check_network.py และ scripts/check_metal.py ก่อนออกชุดติดตั้ง

ดู benchmarks/training/REPORT.md และตัวอย่าง examples/train_device.tai

### สถานะ v0.1.0-alpha.1

สร้างแพ็กเกจ Mac จากสำเนาสะอาดของ commit ปัจจุบันด้วย `bash scripts/release_mac.sh dist` แพ็กเกจ Linux และ Windows สร้างบน GitHub เมื่อ push สาขา `release/...` ทั้งสามระบบใช้ scripts/package.py ติดตั้งและลองใช้จากไฟล์จริง ใช้ cargo test --release --locked เพื่อตรวจชุดทดสอบหลัก และ python3 benchmarks/alpha.py OLD_CLI NEW_CLI เพื่อวัดเวลาและ RAM บน Mac

### เกณฑ์ก่อนประกาศ v0.1.0 Alpha

1. ระบุไวยากรณ์หลักที่รองรับพร้อมตัวอย่างการใช้งานและข้อผิดพลาดที่พบบ่อย ตรวจให้โหมด run และ Native ให้ผลตรงกัน
2. ทดสอบเริ่มจาก ZIP ในโฟลเดอร์ว่าง ตรวจเครื่องมือที่ต้องติดตั้งก่อนใช้แต่ละคำสั่ง
3. ทำบทเรียนจาก CSV ไปยัง SQLite แล้วแสดงผลบนเว็บและแอป ทดสอบจากชุดติดตั้งโดยไม่เปิดซอร์ส Rust
4. เก็บผลจากผู้ทดลองใหม่ก่อนประกาศ Alpha ระบุข้อจำกัดและสิ่งที่ยังเปลี่ยนได้ในรุ่นทดลอง

หลังประกาศ Alpha จะเหลือ 10 รุ่นรวม v1.0.0 หากมี RC หนึ่งครั้งและไม่มีรุ่นแก้บั๊กแทรก

## 6. วงรอบทดสอบระหว่างแก้ Rust

หลังแก้หนึ่งเรื่องให้รันทันที ถ้าเป็นงาน HTML ใช้ตัวอย่างนี้ เปลี่ยนชื่อชุดทดสอบตามงาน

```sh
cargo fmt
cargo test --locked --bin tai html::
bash scripts/dev.sh quick
bash scripts/dev.sh test
```

test รันชุดทดสอบ Rust โหมด debug สร้าง release แล้วตรวจ HTTP และ HTML ในทั้งสองโหมด สำหรับทดสอบบน Chromium เพิ่มเติมหากมี Python Playwright และ Chromium อยู่แล้ว

```sh
python3 benchmarks/html/browser.py ./target/release/tai
```

ก่อนส่งงานที่แตะโค้ดเฉพาะระบบ ให้ตรวจข้ามระบบด้วย

```sh
bash scripts/check_targets.sh
cargo test --test examples
```

check_targets.sh ตรวจชนิดสำหรับ Linux และ Windows จากเครื่องไหนก็ได้ โดยไม่ต้องมี C toolchain ข้ามระบบ (ไม่ลิงก์และไม่รัน) ส่วน `cargo test --test examples` เทียบผลตัวอย่างกับ tests/golden ถ้าผลเปลี่ยนโดยตั้งใจให้สร้างใหม่ด้วย `TAI_BLESS=1 cargo test --test examples` แล้วตรวจ diff ก่อน commit CI รัน fmt, clippy -D warnings และ test บน macOS, Linux และ Windows จริงเมื่อเปิดใช้ GitHub Actions ของบัญชีแล้ว (ตอนนี้ยังปิดอยู่)

หน้าต่างบนระบบที่ไม่ใช่ macOS เป็นหน้าเว็บ ตอนทดสอบด้วยมือบน Mac ใช้ `TAI_WINDOW=browser` และตั้ง `TAI_NO_BROWSER=1` ถ้าไม่ต้องการให้เปิดเบราว์เซอร์เอง (ลิงก์พิมพ์ทาง stderr) ส่วน `TAI_WINDOW=headless` ใช้กับ window_test ที่ไม่ต้องมี UI

คำสั่ง build ปกติฝังซอร์สและตัวรัน ส่วน --native เรียก rustc ใช้ --native --release เพื่อวัดความเร็ว Native บน Windows ชื่อไฟล์ปลายทางลงท้าย .exe บน macOS ให้ตรวจทั้ง codesign --verify --strict และการเปิดโปรแกรมจริง เพราะลายเซ็นไม่ยืนยันว่าโค้ดเครื่องคงเดิม รัน `python3 scripts/check_studio.py target/release/tai --native` เพื่อตรวจส่วนโค้ดและการใช้งานเว็บหลังย้ายไฟล์

สำหรับตัวอย่างที่พิมพ์ผลแน่นอนและจบเอง เปรียบเทียบผลแบบไบต์ต่อไบต์ อย่าใช้รูปแบบนี้กับเซิร์ฟเวอร์ที่รอรับคำขอตลอดเวลา

```sh
tmp=$(mktemp -d)
cli=./target/release/tai
"$cli" run examples/fibonacci.tai > "$tmp/interpreter.txt"
"$cli" build examples/fibonacci.tai -o "$tmp/embedded"
"$tmp/embedded" > "$tmp/embedded.txt"
diff -u "$tmp/interpreter.txt" "$tmp/embedded.txt"
"$cli" build examples/fibonacci.tai --native --release -o "$tmp/app"
"$tmp/app" > "$tmp/native.txt"
diff -u "$tmp/interpreter.txt" "$tmp/native.txt"
```

ถ้า diff ไม่พิมพ์อะไรและจบด้วยรหัส 0 แสดงว่าผลตรงกัน สำหรับเลขทศนิยมให้ใช้เกณฑ์ความคลาดเคลื่อนและค่าอ้างอิงที่ตรวจสอบได้ด้วย

## 7. วัดความเร็วและ RAM โดยไม่ทับผลเดิม

ปิดงานคอมไพล์หนักก่อนเริ่ม ใช้เครื่องและชุดข้อมูลเดียวกันทั้งก่อนและหลังแก้ ตรวจผลคำนวณทุกครั้ง เก็บเวลาเริ่มโปรแกรม เวลาประมวลผล และ RAM แยกกัน โปรแกรม compare.py บางตัวเขียนทับ raw.csv จึงแนะนำให้วัดในสำเนา

```sh
cargo build --release --locked
run_dir=$(mktemp -d)
cp -R benchmarks examples "$run_dir/"
cp target/release/tai "$run_dir/tai"
"$run_dir/tai" -V
python3 "$run_dir/benchmarks/html/compare.py" "$run_dir/tai"
cat "$run_dir/benchmarks/html/raw.csv"
echo "$run_dir"
```

เมื่อต้องการวัดงานอื่นให้ใช้ run_dir เดิมในหน้าต่าง Terminal เดียวกัน รันทีละรายการและเก็บสำเนา CSV ก่อนปิดงาน

```sh
python3 "$run_dir/benchmarks/web/compare.py" "$run_dir/tai"
python3 "$run_dir/benchmarks/metal/compare.py" "$run_dir/tai"
```

งาน Metal ต้องมี GPU ที่รองรับ งาน DataFrame ต้องมี pandas และ Rscript ตรวจ `python3 -c 'import pandas; print(pandas.__version__)'` และ `command -v Rscript` ก่อน ถ้ามี Rscript ให้รัน

```sh
python3 "$run_dir/benchmarks/dataframe/compare.py" "$run_dir/tai" "$(command -v Rscript)"
```

ถ้าไม่มี Rscript ใน PATH เครื่องต้นฉบับมีตัวเรียก R ที่ใช้ทดสอบครั้งก่อน ลองตรวจและใช้ได้จากโฟลเดอร์ซอร์สเดิม

```sh
test -x ../../work/pre18/r-local && python3 "$run_dir/benchmarks/dataframe/compare.py" "$run_dir/tai" "$PWD/../../work/pre18/r-local"
```

ไฟล์ตัวเรียก R นี้แยกจาก ZIP ซอร์ส อย่าใช้ผลจากคนละช่วงเวลาสรุปว่าสาเหตุเกิดจากโค้ดโดยไม่มีการวัดซ้ำ เกณฑ์ที่เสนอคือถ้าเวลาหรือ RAM แย่ลงเกิน 5% ให้สลับรันทวนอย่างน้อยสามชุดและอธิบายสาเหตุก่อนรวมงาน ตัวเลขนี้เป็นเกณฑ์เตือนเบื้องต้น ยังไม่มีระบบบังคับอัตโนมัติ

ผล SQLite ฐาน v0.0.26 สำหรับ 50,000 แถว Tai Native เขียน 19.835 ms อ่านและรวม 2.628 ms ใช้ RSS 8.477 MiB เทียบกับ Rust 19.548 ms, 2.078 ms และ 4.156 MiB ตามลำดับ งานปรับประสิทธิภาพที่ยังเหลือคือหลีกเลี่ยง Array ต่อแถวระหว่างป้อนข้อมูลจำนวนมากและลดต้นทุนการอ่านคอลัมน์โดยยังตรวจชนิดข้อมูลทุกแถว ใช้ benchmarks/sqlite/compare.py ในสำเนา เพิ่ม DBI และ RSQLite ใน R ก่อนทดสอบ

## 8. สร้างรุ่นทดสอบและติดตั้ง

1. ตรวจ diff และทดสอบส่วนที่แก้ เพิ่มตัวอย่างใน examples และลงข้อจำกัดใน README.md
2. เมื่อจะออกรุ่นใหม่ เปลี่ยนเลขใน Cargo.toml แล้วรัน `cargo check` เพื่ออัปเดตรุ่น Tai ใน Cargo.lock ตรวจ diff ว่า dependency ไม่เปลี่ยนโดยไม่ตั้งใจ อัปเดต README.md, editors/vscode/extension/package.json, package-lock.json และ editors/vscode/extension.vsixmanifest ให้ตรงกัน
3. หากแก้ส่วนขยาย ให้สร้าง VSIX ใหม่จากโฟลเดอร์ editors/vscode ที่มี dependency ครบ ตัวอย่างนี้สร้างไฟล์ใหม่ในโฟลเดอร์ชั่วคราวก่อนคัดลอกกลับ ตรวจว่ารายชื่อไฟล์ไม่มีข้อมูลส่วนตัว

```sh
(
  set -e
  cd editors/vscode
  work_dir=$(mktemp -d)
  zip -qr "$work_dir/tai.vsix" '[Content_Types].xml' extension.vsixmanifest extension -x '*/.DS_Store'
  unzip -tq "$work_dir/tai.vsix"
  cp "$work_dir/tai.vsix" tai.vsix
)
```

4. รันชุดตรวจเต็มบน Mac arm64 ด้วย `bash scripts/dev.sh preview` ซึ่งเรียก scripts/preview.sh ตรวจ fmt, Clippy, Rust ทั้งสองโหมด, ข้อมูล, AI, LSP, HTTP, HTML และตัวอย่างที่แตกจาก ZIP ขั้นตอนนี้ใช้เวลาหลายนาที ต้องมี Python พร้อม NumPy และเครื่องมือ Rust บันทึก ZIP และ SHA-256 ในโฟลเดอร์แม่ของซอร์ส ชื่อเดิมจะถูกเขียนใหม่เมื่อใช้เลขรุ่นเดิม
5. ตรวจแพ็กเกจก่อนติดตั้ง

```sh
version=$(./target/release/tai -V | awk '{print $3}')
name="tai-$version-macos-arm64"
(cd .. && shasum -a 256 -c "$name.zip.sha256")
unzip -tq "../$name.zip"
```

6. หลังผ่านทุกขั้นและต้องการเปลี่ยน CLI ที่ใช้งานจริง จึงติดตั้งในเครื่อง คำสั่ง cargo install จะแทนที่รุ่นเดิม ส่วน VS Code อาจต้อง Reload Window

```sh
cargo install --path . --locked
"$HOME/.cargo/bin/tai" -V
"/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code" --install-extension "$PWD/editors/vscode/tai.vsix"
python3 scripts/check_lsp.py "$HOME/.cargo/bin/tai"
```

7. เปิด Terminal ใหม่ ตรวจ `which -a tai` และ `tai -V` หากยังเป็นรุ่นเก่าให้ตรวจ PATH ทดสอบแอปจริงก่อนบันทึก Git และติด tag ให้ตรงรุ่น เก็บซอร์สและ lockfile สำรองทุกครั้ง
8. หากต้องย้อนกลับ ให้แตก ZIP ซอร์สรุ่นที่ผ่านในโฟลเดอร์ใหม่ ไม่ทับโฟลเดอร์ปัจจุบัน เข้าโฟลเดอร์ที่มี Cargo.toml ทดสอบก่อน แล้วใช้ขั้นติดตั้งข้างบนกับซอร์สเก่า การเปิด ZIP สำหรับผู้ใช้แล้วรัน `./tai -V` ช่วยลองรุ่นเดิมโดยไม่เปลี่ยน CLI ที่ติดตั้ง

## 9. แผนรุ่นที่เสนอไปถึง v1.0.0

| รุ่น | งาน | หลักฐานที่ต้องได้ก่อนปิดงาน |
|---|---|---|
| 0.0.26 | SQLite, parameter binding, transaction จากนั้นออกแบบ ORM | บันทึกและอ่านซ้ำ ปิดเปิดใหม่ rollback และทดสอบชนิดข้อมูลสองโหมด |
| 0.0.27 | Native App UI บน Mac | แอปเดียวที่มีปุ่ม ฟอร์ม ตาราง และบันทึกข้อมูลได้ เปิดใหม่แล้วยังใช้ได้ |
| 0.0.28 | ยกระดับระบบแพ็กเกจที่มี new, add, list, lock อยู่แล้ว | สร้างโปรเจกต์ใหม่ แก้ dependency และ build ซ้ำจาก lockfile ได้ |
| 0.0.29 | ลดเวลา compile, startup และการคัดลอกข้อมูล | วัดก่อนและหลังทั้งโปรแกรมเล็ก ตารางขนาดใหญ่ และโปรแกรมที่ไม่เรียกใช้ AI |
| 0.0.30 | AI training, Metal และ CPU fallback | เทียบ gradient และผลหลังฝึกกับค่าอ้างอิง พร้อมวัดเวลาและ RAM ทั้งงาน |
| 0.1.0 Alpha | ไวยากรณ์หลักและตัวอย่างครบ | คนอื่นติดตั้งตามคู่มือและสร้างแอปข้อมูลได้โดยไม่เปิดซอร์ส Rust |
| 0.2–0.4 | เสถียรภาพชนิดข้อมูล ข้อผิดพลาด และเครื่องมือนักพัฒนา | สเปกภาษา ชุดทดสอบไฟล์ถูกและผิด ตำแหน่งบรรทัดชัดเจน และการทำงานตรงกันสองโหมด |
| 0.5–0.7 | Web, App, DB, AI ใช้ร่วมกัน | แอปตัวอย่างนำเข้า CSV เก็บ SQLite ฝึกโมเดล ทำนาย และแสดงผลทั้งเว็บกับแอป ตรวจงานพร้อมกันและทรัพยากรระยะยาว |
| 0.8 Beta | ทดสอบภายนอกและแพ็กเกจติดตั้ง | ตรวจบน Mac สะอาด ระบุ macOS ที่รองรับ วัดประสิทธิภาพเทียบฐานเดิม จัดการบั๊กที่ทำให้ข้อมูลเสียหรือเครื่องค้าง |
| 0.9 และ 1.0.0-rc | ตรึง API และตรวจรุ่นก่อนปล่อย | คู่มือย้ายรุ่น ความเข้ากันได้ย้อนหลัง แผนย้อนกลับ ตรวจใบอนุญาต ความปลอดภัย และแพ็กเกจเผยแพร่ |
| 1.0.0 | รุ่นเสถียรตามขอบเขตที่ประกาศ | ผ่านรายการตรวจด้านล่างพร้อมหลักฐานจริงก่อนเปลี่ยนเลขรุ่น |

## 10. รายการตรวจ v1.0.0

- [ ] ระบุแพลตฟอร์มและสัญญาของภาษา API, CLI, ไฟล์โมเดลและ lockfile รวมถึงนโยบายเปลี่ยนแปลงหลัง 1.0
- [ ] มีการทดสอบอัตโนมัติจากซอร์สสะอาดบนเครื่องที่รองรับ ตรวจทั้ง Interpreter และ Native รวมกรณีผิดพลาด
- [ ] ตัวอย่าง DataFrame, AI, Web และ Native App ใช้ร่วมกับ SQLite ได้จริง มีวิธีสำรองและกู้ข้อมูล
- [ ] มีหลักฐานเวลาเริ่มโปรแกรม เวลา compile, throughput, p95, RAM และการรันต่อเนื่อง ระบุฮาร์ดแวร์และข้อจำกัด ตรวจความถูกต้องก่อนนับคะแนน
- [ ] ตรวจเส้นทางจัดการข้อมูลภายนอก ทรัพยากร การเชื่อมต่อพร้อมกัน สิทธิ์เข้าถึง และภาวะผิดพลาด หากประกาศรองรับเว็บสาธารณะต้องตรวจการตั้งค่า HTTPS และโหลดจริงก่อน
- [ ] ไม่มีบั๊กระดับวิกฤตที่ยังเปิด มีคู่มือติดตั้ง อัปเกรด ย้อนรุ่น ตัวอย่าง โครงการทดสอบ และช่องทางแจ้งปัญหา
- [ ] ระบุสิทธิ์ใช้งานและไลเซนส์ dependency ตรวจลายเซ็น SHA-256 และการรับรองแพ็กเกจ macOS ตามช่องทางเผยแพร่ ทดสอบติดตั้งจากไฟล์ที่จะส่งจริง
- [ ] มีผลทดสอบจากผู้ทดลองนอกทีมและอนุมัติการเผยแพร่สาธารณะ รุ่น Preview ในเครื่องยังไม่ผ่านเกณฑ์ทั้งหมดนี้

## 11. วิธีจบงานแต่ละครั้ง

บันทึกวันที่ รุ่น ไฟล์ที่แก้ คำสั่งที่รัน ผลก่อนและหลัง สิ่งที่ยังไม่ผ่าน และงานแรกของวันถัดไป ถ้าใช้ Git ให้ตรวจ `git status --short` และ `git diff` ก่อนเลือกไฟล์ commit เก็บเฉพาะงานที่ตั้งใจ ไม่ต้องเปลี่ยนเวอร์ชันทุกครั้งที่นั่งพัฒนา

ตัวอย่างข้อความใช้เริ่มรอบถัดไปกับ Codex

> เปิดโฟลเดอร์ Documents/Tai อ่าน DEVELOP-TH.md ตรวจซอร์สจริงและเตรียม v0.1.0 Alpha ตามหัวข้อ 5 ทดสอบการติดตั้งและบทเรียนจาก ZIP พร้อมระบุข้อจำกัด อย่าเผยแพร่สาธารณะ
