# Tai 0.2.0 บน Mac Apple Silicon

ชุดทดลองในเครื่อง ยังไม่ได้รับการรับรองจาก Apple ใช้เฉพาะไฟล์ที่รู้แหล่งที่มา หาก macOS บล็อก ให้หยุดและตรวจสอบที่มาของไฟล์

## ติดตั้งจาก ZIP

แตกไฟล์แล้วเปิด Terminal ในโฟลเดอร์ที่มีไฟล์ tai กับ install.sh ใช้คำสั่งต่อไปนี้โดยไม่ต้องใช้ sudo หรือ Rust

```sh
bash install.sh
export PATH="$HOME/.local/bin:$PATH"
tai --version
tai main.tai
```

ควรเห็น Tai Core 0.2.0 และผลรวม 60 หากเปิด Terminal ใหม่แล้วยังพบรุ่นเก่า ให้เพิ่มบรรทัด export ข้างต้นใน ~/.zshrc ตัวติดตั้งจะไม่เขียนทับโปรแกรมอื่น หากต้องการใช้แบบพกพาให้รัน ./tai main.tai ได้ทันที

## ข้อความแบบใหม่ใน 0.2.0

ลอง `tai examples/greeting.tai` แล้วแก้ตัวแปร name ในไฟล์ โปรแกรมจะแสดงชื่อนั้นตรง {name} ของ `f"สวัสดี {name}"` ถ้าสะกดชื่อผิด ให้ดูรหัส T101 และคำแนะนำ ดู LANGUAGE-TH.md สำหรับตัวอย่างเพิ่มเติม

## ลองเขียนเอง

สร้างไฟล์ price.tai ด้วยโปรแกรมแก้ไขข้อความแบบ plain text แล้วรัน `tai price.tai`

```tai
fn double(x) = x * 2
prices = [10, 20, 30]
var total = 0
for price in prices {
    total += price
}
if total > 0 { print(double(total)) }
```

ควรได้ 120 ลองเอา var ออกแล้วรันอีกครั้ง Tai จะชี้บรรทัดที่เปลี่ยนค่าและแนะนำให้ใส่ var ตรงที่ประกาศ total ลองเปลี่ยน print เป็น pritn เพื่อดูคำแนะนำชื่อที่สะกดใกล้กัน ใช้ `tai check price.tai` เพื่อตรวจโดยไม่รัน และ `tai fmt price.tai --write` เพื่อจัดรูปแบบไฟล์

## ตั้งชื่อเป็นภาษาไทย

```tai
คะแนน = 75
if คะแนน >= 80 {
    print("ดีมาก")
} else if คะแนน >= 50 {
    print("ผ่าน")
} else {
    print("ลองใหม่")
}
```

ควรเห็นคำว่า ผ่าน รัน `tai examples/basics.tai` เพื่อดูใบเสร็จที่ใช้ลูป `break`, `continue`, `round` และ `fixed`

## ทำแอปจากข้อมูล

```sh
tai new demo --studio
cd demo
tai test
tai run
tai run -- web
```

เปิด http://127.0.0.1:8083/ แล้วกด Control+C ใน Terminal เมื่อต้องการปิดเว็บ จากนั้นลอง `tai run -- app` ดูคำอธิบายข้อมูลและวิธีเพิ่มจุดทดสอบใน README.md ของ demo

ใช้ `tai build -o studio` แล้ว `./studio` เพื่อรันแบบฝังซอร์ส ต้องมี points.csv ในโฟลเดอร์ที่รัน เก็บ studio.sqlite ไว้เพื่อรักษาประวัติ ใช้ `tai build --native --release -o studio_fast` เมื่อติดตั้ง rustc และเครื่องมือพัฒนา macOS แล้ว

## ข้อจำกัด

คำแนะนำเป็นภาษาอังกฤษและครอบคลุมข้อผิดพลาดส่วนหนึ่ง การชี้ตำแหน่งในโมดูลที่ import หรือข้อความหลายภาษาอาจคลาดเคลื่อน โค้ดที่ฝังในโปรแกรมยังอ่านออกได้ ห้ามใส่รหัสลับลงในซอร์ส ไวยากรณ์และ API อาจเปลี่ยนก่อน 1.0
