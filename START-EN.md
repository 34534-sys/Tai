# Start with Tai 2.0.0

About 20 minutes. You need no programming experience and no administrator rights. The reference guides are in Thai; this page covers what most programs need.

## 1. Install

**Mac with Apple Silicon, or Linux:** open Terminal, paste this line and press Enter.

```sh
curl -fsSL https://raw.githubusercontent.com/34534-sys/Tai/main/install.sh | bash
```

If it says `Run these two lines once`, copy the two lines it prints and run them. You do this only once.

**Windows 10 or 11:** open PowerShell, paste this line and press Enter. Then close PowerShell and open it again.

```powershell
irm https://raw.githubusercontent.com/34534-sys/Tai/main/install.ps1 | iex
```

Check that it works. You should see `Tai Core` and a version.

```sh
tai --version
```

## 2. Your first program

Make a file called `price.tai` in a folder of its own, with a plain text editor such as VS Code or Notepad:

```tai
fn double(x) = x * 2
prices = [10, 20, 30]
var total = 0
for price in prices {
    total += price
}
if total > 0 { print(double(total)) }
```

Run it from that folder. It prints 120.

```sh
tai price.tai
```

- `prices = [...]` gives a value a name. A name made with `=` never changes.
- `var total = 0` is for a value that changes later.
- `for ... in ... { }` repeats for each item.
- `fn double(x) = x * 2` names a calculation, so that you can use it again.

Now break it. Take out the word `var` and run it again. Tai shows the line, the reason and what to write instead. The code at the end, such as `T103`, is always the same for the same kind of mistake.

`tai check price.tai` looks for mistakes without running. `tai fmt price.tai --write` tidies the layout.

## 3. Things that surprise people

```tai
print(5 / 2, 5 / 2.0)
fn add(a, b) { return a + b }
print(add(1, 2))
var names = ["Ann"]
names = push(names, "Bo")
print(names, len(names))
```

This prints `2 2.5`, `3` and `["Ann", "Bo"] 2`.

- Two whole numbers divide to a whole number, as in C and Go. Write `5 / 2.0`, or `f64(a) / b` with variables.
- A function with `{ }` gives a value back only with `return`. The short form `fn add(a, b) = a + b` needs none.
- `push` gives back a new list, so store it: `names = push(names, "Bo")`.
- Text goes in double quotes. Convert before joining: `"Total " + str(25)`, or write `f"Total {total}"`.
- A whole number that grows past 64 bits stops the program. It never turns into a wrong number silently.

### If you know Python

| Python | Tai |
|---|---|
| `def double(x):` | `fn double(x) = x * 2` |
| `if x > 1:` / `elif` | `if x > 1 { ... }` / `else if` |
| `for i in range(5):` | `for i in 0..5 { ... }` |
| `for i, x in enumerate(xs):` | `for i, x in xs { ... }` |
| `and`, `or`, `not` | `&&`, `\|\|`, `!` |
| `True`, `False` | `true`, `false` |
| `7 // 2` and `2 ** 3` | `7 / 2` and `pow(2, 3)` |
| `items.append(4)` | `items = push(items, 4)` |
| `items[-1]`, `items[1:3]` | `items[len(items) - 1]`, `slice(items, 1, 3)` |
| `"a" in d` | `has(d, "a")` |
| `int("12")`, `float("1.5")` | `parse_int("12")`, `parse_float("1.5")` |
| `lambda x: x * 2` | `fn(x) = x * 2` |
| `[x * 2 for x in xs if x > 1]` | `map(filter(xs, fn(x) = x > 1), fn(x) = x * 2)` |
| `try: ... except:` | `r = attempt(...)`, then look at `r.ok` |

## 4. Lists, dictionaries and your own types

```tai
struct Item { name: String, price: Int }
enum Payment { Cash, Card(last4: String) }

items = [Item("tea", 45), Item("coffee", 60)]
for i, item in items { print(i, item.name, item.price) }

stock = {"tea": 12, "coffee": 0}
for name, left in stock {
    if left == 0 { print(f"{name} is sold out") }
}

fn say(p) {
    match p {
        Cash { return "cash" }
        Card(last4) { return "card ending " + last4 }
    }
}
print(say(Card("6411")), say(Cash))
```

If you forget one kind in a `match`, Tai tells you before the program starts.

## 5. When something can go wrong

```tai
r = attempt(parse_int("twelve"))
if r.ok { print(r.value) } else { print("Not a number") }
```

Without `attempt`, the program stops and shows the line.

## 6. Tables

```tai
orders = dataframe({
    "shop": ["North", "South", "North", "South"],
    "price": [120, 80, 60, 200]
})
print(orders
    |> filter(price >= 70)
    |> group_by(shop)
    |> summarize(total = sum(price), orders = count())
    |> arrange(desc(total)))
```

Read `|>` as "and then". Use `read_csv("file.csv")` in place of `dataframe(...)` for a CSV file.

## 7. A project, and a program for others

```sh
tai new demo --studio
cd demo
tai test
tai run
tai run -- web
```

This project trains a small model, keeps its results in SQLite and shows them on a web page. Open the address that it prints, http://127.0.0.1:8083/. Press Control+C to stop it. Its page and messages are in Thai.

```sh
tai build price.tai -o price
```

This makes one file that runs without Tai on the same kind of system. Your code is inside it and can be read, so keep passwords out of the code.

## If you are stuck

| What you see | What to do |
|---|---|
| `command not found: tai` or `not recognized` | Close Terminal and open it again. If that does not help, run the installer again and run the two lines it prints. |
| macOS says it cannot open Tai | A browser marked the download, and Tai has no Apple certificate. Use the `curl` line in step 1. |
| `is another program` | You already have another program called `tai`. Choose another folder with `TAI_BIN_DIR`. |
| `there is no ready-made Tai` | There is no download for your kind of computer. Build it from the source with Rust. |
| Messages in the wrong language | Set `TAI_LANG=en` or `TAI_LANG=th`. |
| Something else | Open an [issue](https://github.com/34534-sys/Tai/issues) without personal data. |

Go on with the `examples` folder of the [download](https://github.com/34534-sys/Tai/releases), or the [language guide](LANGUAGE-TH.md) in Thai. Its code reads the same in any language.
