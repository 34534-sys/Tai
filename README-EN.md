# Tai 1.0.0-rc.2

A small programming language that is easy to read and lets you name things in Thai or any other language. Tables, SQLite, a local web server and training of small models are part of the one program, with nothing else to install. · [ภาษาไทย](README.md)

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

**While Tai is a test version (rc), install it from the [web page](https://34534-sys.github.io/Tai/)**, which has the downloads and every step. The lines below work once a full version is out.

macOS on Apple Silicon, and Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/34534-sys/Tai/main/install.sh | bash
```

Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/34534-sys/Tai/main/install.ps1 | iex
```

The installer needs no administrator rights, checks the SHA-256 of the download, never replaces another program called `tai`, and keeps the version before.

| To | macOS and Linux | Windows |
|---|---|---|
| upgrade | run the same line again | run the same line again |
| go back to the version before | `curl -fsSL https://raw.githubusercontent.com/34534-sys/Tai/main/install.sh \| bash -s -- --rollback` | `& ([scriptblock]::Create((irm https://raw.githubusercontent.com/34534-sys/Tai/main/install.ps1))) -Rollback` |
| remove | the same with `--uninstall` | the same with `-Uninstall` |

There are ready-made programs for macOS 11 or later on Apple Silicon, Linux on x86-64 with glibc 2.34 or later (programs with a database also need its `libsqlite3.so.0`), and Windows 10 or later on x86-64. Elsewhere, build from the source with `cargo build --release`.

Tai has no Apple or Microsoft certificate. macOS blocks a copy that a browser downloaded, so use the line above, or compare the SHA-256 yourself before you allow it.

## First steps

Save this as `price.tai` and run `tai price.tai`:

```tai
fn double(x) = x * 2
prices = [10, 20, 30]
var total = 0
for price in prices {
    total += price
}
if total > 0 { print(double(total)) }
```

It prints 120. A name made with `=` stays the same; write `var` before a name that changes. `Int / Int` drops the fraction, so write `5 / 2.0` for 2.5.

| Command | What it does |
|---|---|
| `tai check price.tai` | finds mistakes without running |
| `tai fmt price.tai --write` | formats the file |
| `tai build price.tai -o price` | makes one program that runs without Tai |
| `tai new demo --studio` | makes a project that trains a small model, keeps results in SQLite and shows them on a local web page |
| `tai test` | runs the tests of a project |

Tables read like a list of steps:

```tai
orders = dataframe({"shop": ["A", "B", "A"], "price": [120, 80, 60]})
print(orders
    |> filter(price > 70)
    |> group_by(shop)
    |> summarize(total = sum(price), orders = count()))
```

The full guides are in Thai: [start](START-TH.md), [language](LANGUAGE-TH.md), [reference](docs/REFERENCE-TH.md) and [what stays the same in 1.x](docs/STABILITY-TH.md). The code in them runs as it is.

## Limits

- The web server answers only on 127.0.0.1, one request at a time and without HTTPS. It is for your own computer.
- Models have dense layers only. The GPU is used only on macOS.
- Tai is not a sandbox. A program can read files and start programs with your rights, so run only code that you trust.

## Report a problem

Open an [issue](https://github.com/34534-sys/Tai/issues) with the output of `tai --version` and the shortest code that shows the problem. Issues are public, so leave out personal data and real work data.

## Licence

Copyright 2026 34534-sys. Tai is under the [Mozilla Public License 2.0](LICENSE). In short, and the licence itself decides:

- You may use, change, share and sell Tai.
- If you pass on Tai files that you changed, their source stays under the same licence.
- Programs that you write in Tai are yours, under any licence you like.
- A program made with `tai build` contains Tai. When you pass it on, say that it contains Tai and that the source of Tai is at https://github.com/34534-sys/Tai, and pass on THIRD-PARTY.txt too.

The licences of the libraries inside Tai are in [THIRD-PARTY.txt](THIRD-PARTY.txt).
