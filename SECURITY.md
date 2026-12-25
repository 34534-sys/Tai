# ความปลอดภัย / Security

**ไทย:** โปรแกรม Tai อ่านเขียนไฟล์และเรียกโปรแกรมอื่นได้เท่ากับผู้ที่รัน ยังไม่มีการจำกัดสิทธิ์ อย่ารันโค้ดที่ไม่ไว้ใจ `serve` เปิดเฉพาะในเครื่องและไม่มี HTTPS อย่านำไปเปิดสาธารณะ

ถ้าพบช่องโหว่ เปิด Issue ที่บอกเพียงว่า "พบปัญหาความปลอดภัย" โดยไม่ใส่รายละเอียดหรือวิธีโจมตี แล้วรอช่องทางส่วนตัว แก้ให้เฉพาะรุ่นล่าสุด

**English:** A Tai program can use files and start other programs like the person who runs it. There is no sandbox, so do not run code you do not trust. `serve` listens on this computer only, without HTTPS.

To report a vulnerability, open an issue that only says you found a security problem, without details, and wait for a private channel. Only the latest version gets fixes.
