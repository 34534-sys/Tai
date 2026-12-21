# Nora 0.0.4 บน Apple M5

macOS 26.6.2 • ARM64 • rustc 1.100.1

| งาน | run (ms) | Native (ms) | Rust (ms) | Native RSS (MiB) |
|---|---:|---:|---:|---:|
| บวก 1 ล้านรอบ |13.632|5.915|5.788|1.531|
| Array 500000 รอบ |14.599|5.504|5.796|1.531|
| Fibonacci(27) |17.529|7.649|6.177|1.531|
| Matrix 512×512 |10.833|10.245|10.237|4.547|

วัดเวลาเปิดโปรเซสใหม่จนจบด้วย perf_counter_ns รอบ /usr/bin/time -l รวมต้นทุนเครื่องมือและการพิมพ์ ไม่รวมเวลาคอมไพล์ อุ่นเครื่อง 1 ครั้งแล้วหมุนลำดับ 12 รอบต่อระบบ ตรวจผลทุกครั้ง รายงานมัธยฐานเวลาและ Peak RSS งานสั้นมีต้นทุนเริ่มโปรเซสสูง จึงใช้ผลนี้สรุปความเร็วเฉพาะลูปไม่ได้

Rust ใช้ -O, target-cpu=native, overflow-checks=yes และ black_box บนอินพุต ส่วน Nora build --release ใช้ opt-level=3 และ checked arithmetic บน Int ค่าคงที่ในไฟล์ Nora อาจถูกปรับโดย LLVM ได้มากกว่า โปรแกรม Rust รวม 4 งานในตัวเดียว ส่วน Nora สร้างไฟล์แยกตามงาน Matrix ใช้ NEON kernel เดียวกัน ไม่ควรสรุปว่า Nora เร็วกว่า Rust จากผลต่างเล็กน้อย

รันจากโฟลเดอร์โปรเจกต์ด้วย python3 benchmarks/native/compare.py target/release/tai ซึ่งจะเขียน raw.csv และ summary.csv ใหม่
