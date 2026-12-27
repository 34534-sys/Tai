# Tai

A small programming language that is easy to read. You can name things in English, Thai or any other language. Tables, SQLite, a local web server and training of small models are part of the one program, with nothing else to install.

**[Download and install, step by step](https://34534-sys.github.io/Tai/)** · [ภาษาไทยอยู่ด้านล่าง](#ภาษาไทย)

```tai
fn after_discount(price, percent) = price - price * percent / 100

basket = [120, 250, 80]
var total = 0
for price in basket {
    total += after_discount(price, 10)
}
print(f"Pay {total} baht")
```

This prints `Pay 405 baht`.

## Install

The newest version to download is **1.0.0-rc.5**, a test version. Keep a backup of important data.

Mac with an Apple chip, and Linux on x86-64:

```sh
curl -fsSL https://raw.githubusercontent.com/34534-sys/Tai/v1.0.0-rc.5/install.sh | TAI_VERSION=1.0.0-rc.5 bash
```

Windows 10 or 11 on x86-64, in PowerShell:

```powershell
$env:TAI_VERSION = '1.0.0-rc.5'; irm https://raw.githubusercontent.com/34534-sys/Tai/v1.0.0-rc.5/install.ps1 | iex
```

Then run `tai --version`. If the terminal does not find `tai`, follow the [install page](https://34534-sys.github.io/Tai/#help). It also has the ZIP files, and how to update, go back or remove Tai.

## Read more

| Guide | Use it to |
|---|---|
| [Guide in English](https://github.com/34534-sys/Tai/blob/v1.0.0-rc.5/README-EN.md#first-steps) | see the commands, tables and limits |
| [START-TH](https://github.com/34534-sys/Tai/blob/v1.0.0-rc.5/START-TH.md) (Thai) | learn from zero |
| [LANGUAGE-TH](https://github.com/34534-sys/Tai/blob/v1.0.0-rc.5/LANGUAGE-TH.md) (Thai) | look up how to write Tai, and what an error means |
| [Changes](https://github.com/34534-sys/Tai/blob/v1.0.0-rc.5/CHANGELOG.md) (Thai) | see what is new |

## Before you rely on it

- A Tai program can reach the same files as you can. Run only code you trust.
- The web server works only on your own computer, not for public websites.
- Models are small, with dense layers only. The GPU is used only on a Mac.

## Which code is where

This branch, `main`, still holds the source of 0.2.0. The source of the version above is at the tag [`v1.0.0-rc.5`](https://github.com/34534-sys/Tai/tree/v1.0.0-rc.5), and work on 1.0.0 is in the branch [`release/1.0.0`](https://github.com/34534-sys/Tai/tree/release/1.0.0).

## Problems and licence

Open an [issue](https://github.com/34534-sys/Tai/issues) with the output of `tai --version` and the shortest code that shows the problem. Everyone can read it, so leave out personal information.

Copyright 2026 34534-sys. Tai is under the [Mozilla Public License 2.0](https://github.com/34534-sys/Tai/blob/release/1.0.0/LICENSE). Programs that you write in Tai are yours.

---

## ภาษาไทย

Tai เป็นภาษาโปรแกรมที่อ่านง่ายและตั้งชื่อเป็นภาษาไทยได้ มีตารางข้อมูล SQLite เว็บในเครื่อง และการฝึกโมเดลขนาดเล็กมาในโปรแกรมเดียว

**[ดาวน์โหลดและติดตั้งทีละขั้น](https://34534-sys.github.io/Tai/th.html)**

```tai
fn หลังลด(ราคา, ส่วนลด) = ราคา - ราคา * ส่วนลด / 100

ตะกร้า = [120, 250, 80]
var รวม = 0
for ราคา in ตะกร้า {
    รวม += หลังลด(ราคา, 10)
}
print(f"จ่าย {รวม} บาท")
```

ผลคือ `จ่าย 405 บาท`

- รุ่นล่าสุดที่โหลดได้คือ **1.0.0-rc.5** ซึ่งเป็นรุ่นทดสอบ ให้สำรองข้อมูลสำคัญไว้
- เริ่มเรียนจาก [บทเรียนแรก](https://github.com/34534-sys/Tai/blob/v1.0.0-rc.5/START-TH.md) แล้วค้นไวยากรณ์และข้อผิดพลาดใน [คู่มือภาษา](https://github.com/34534-sys/Tai/blob/v1.0.0-rc.5/LANGUAGE-TH.md)
- โปรแกรม Tai เข้าถึงไฟล์ได้เท่ากับคุณ รันเฉพาะโค้ดที่ไว้ใจ
- สาขา `main` ยังเป็นโค้ดของ 0.2.0 ส่วนโค้ดของรุ่นที่โหลดได้อยู่ที่ tag `v1.0.0-rc.5`
- พบปัญหาให้แจ้งที่ [GitHub Issues](https://github.com/34534-sys/Tai/issues) ทุกคนอ่านได้ จึงอย่าใส่ข้อมูลส่วนตัว
- ใช้ใบอนุญาต [MPL 2.0](https://github.com/34534-sys/Tai/blob/release/1.0.0/LICENSE) โปรแกรมที่คุณเขียนด้วย Tai เป็นของคุณ
