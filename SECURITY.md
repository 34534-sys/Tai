# ความปลอดภัย / Security

**ไทย:** โปรแกรม Tai อ่านเขียนไฟล์และเรียกโปรแกรมอื่นได้เท่ากับผู้ที่รัน จำกัดได้ด้วย `[permissions]` ใน tai.toml บน Mac เพิ่มชั้นของระบบปฏิบัติการได้ด้วย `--sandbox` ระบบอื่นยังไม่มี และยังไม่มีผู้ตรวจภายนอก จึงยังไม่ควรรันโค้ดที่ไม่ไว้ใจ สิ่งที่รับประกันอยู่ใน [สัญญาความปลอดภัย](docs/SECURITY-CONTRACT-TH.md) ขอบเขตอยู่ใน [docs/THREATS-TH.md](docs/THREATS-TH.md) `serve` เปิดเฉพาะในเครื่องและไม่มี HTTPS อย่านำไปเปิดสาธารณะ

ถ้าพบช่องโหว่ เปิด Issue ที่บอกเพียงว่า "พบปัญหาความปลอดภัย" โดยไม่ใส่รายละเอียดหรือวิธีโจมตี แล้วรอช่องทางส่วนตัว แก้ให้เฉพาะรุ่นล่าสุด

**English:** A Tai program can use files and start other programs like the person who runs it. `[permissions]` in tai.toml limits it, and on a Mac `--sandbox` puts the sandbox of the system behind that. Other systems have none yet and nobody outside has reviewed it, so do not run code you do not trust. `serve` listens on this computer only, without HTTPS.

To report a vulnerability, open an issue that only says you found a security problem, without details, and wait for a private channel. Only the latest version gets fixes.
