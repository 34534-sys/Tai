# Tai Portable Core Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development to implement this plan task-by-task.

**Goal:** Tai builds, passes its tests and behaves the same on macOS, Linux and Windows, with `window()` falling back to a local browser page off macOS.

**Architecture:** Platform-neutral logic stays in shared modules; macOS-only bridges (Metal, AppKit, system SQLite) sit behind `#[cfg(target_os = "macos")]`; other targets get a bundled SQLite and a browser-based window. Local verification runs on macOS (tests + `cargo check`/`clippy` for `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-msvc`); `.github/workflows/ci.yml` runs the real three-OS tests once GitHub Actions is enabled for the account.

**Tech Stack:** Rust 2024 (rustc 1.100), deps today: serde_json, sha2, toml_edit. Spec: `docs/superpowers/specs/2026-12-22-tai-portable-core-design.md`.

## Global Constraints

- Behaviour on macOS must not change: every existing test passes, `examples/*.tai` outputs unchanged, `python3 scripts/check_ui.py ./target/release/tai` still passes.
- New dependencies only where this plan names them (`libsqlite3-sys` with `bundled`, non-macOS only). No `unsafe` beyond the existing FFI bridges.
- `cargo fmt --check` clean; zero warnings from `cargo build --all-targets` on the host AND from `cargo check --locked --all-targets --target x86_64-unknown-linux-gnu` and `--target x86_64-pc-windows-msvc` (CI runs `clippy -D warnings` on all three; clippy is not installed locally).
- User-facing error messages are plain English like the existing ones (`"window requires macOS"` style), lower-case start, no trailing period.
- Commit messages end with a blank line and `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never commit `target/` or `.superpowers/`.
- Browser window security: listen on 127.0.0.1 only, random 128-bit token (hex) required on every request, `Host` must equal `127.0.0.1:PORT`, responses carry `Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'` (or stricter inline-hash equivalent), no external resources, POST bodies capped at 64 KiB.

---

### Task 1: Clean non-macOS build (warnings, paths, platform errors)

**Files:** whichever files `cargo check --target …` flags; `src/data.rs` (`app_data_dir`), `src/lsp.rs` (`path`), `tests/cli.rs` (`file_error`), `src/main.rs` / `src/compiler.rs` (`--app`, native build guards).

Requirements:
1. `cargo check --locked --all-targets --target x86_64-unknown-linux-gnu` and `--target x86_64-pc-windows-msvc` print zero warnings (today: 8 unused-variable/unused-mut/dead-variant warnings in code whose other use is macOS-gated). Fix by gating or using the values, not by blanket `#[allow]`.
2. `app_data_dir(name)`: macOS `~/Library/Application Support/NAME` (unchanged); Linux `$XDG_DATA_HOME/NAME` when XDG_DATA_HOME is an absolute path, else `~/.local/share/NAME`; Windows `%APPDATA%\NAME` (error `"APPDATA is unavailable"` if unset or not absolute). Keep the existing name validation. Unit test the path choice through a pure helper that takes the env values as arguments.
3. LSP `path(uri)`: accept Windows file URIs `file:///C:/dir/a%20b.tai` → `C:/dir/a b.tai` (strip the slash before a drive letter) in addition to the current Unix form. Unit tests for both.
4. `tests/cli.rs::file_error` uses `/dev/stdin`: write the source to a temp file instead so it runs on every OS.
5. `tai build --app` on non-macOS → error `"--app requires macOS"`. `tai build` (native) of a program that uses SQLite functions or `window`/`window_test` on non-macOS → error `"native build of SQLite or window programs requires macOS in this version"`; programs without them keep building. Add tests that are `#[cfg(not(target_os = "macos"))]` for these errors plus a host-independent unit test of the decision function.
6. `train(..., device="metal")` / Metal selection off macOS → error message must say Metal requires macOS; check the existing text and test it with a `cfg(not(macos))` test.

Verify: host `cargo test --locked` all pass, both `cargo check` targets warning-free, `cargo fmt --check`.

### Task 2: Shared window logic + headless `window_test` everywhere

**Files:** `src/ui.rs` (split), new `src/ui/` submodules if cleaner (`ui/common.rs`, `ui/mac.rs`), `src/ui.m` read-only for semantics.

Requirements:
1. Move platform-neutral helpers (`text`, `dict`, `array`, `fields`, `string`, `labels`, `config` validation, row rendering in `apply`, `script` event parsing) out of `mod mac` so both backends share one implementation. `config` returns a neutral struct (title, label, placeholder, buttons, headers, columns); the Mac backend serialises it to the JSON CString exactly as today; `apply` splits into a neutral "build view update" (message, optional text, rendered rows, keeps raw rows for selection) and a backend "push update".
2. Read `src/ui.m` and document (in a comment) the exact test-mode semantics of `tai_ui_next` with a scripted event: which button index, what text is returned when the script omits `text` (current field text, which a handler can set via `text` in its result), how `row` maps to `selected` and when an out-of-range row is an error, and what an empty script step (end of events) does (closes → `window_test` returns the last handler result).
3. Implement a headless backend used by `window_test` on non-macOS with exactly those semantics (no window, no network). On macOS `window_test` keeps using AppKit (unchanged).
4. Tests (run on every OS, in `src/ui` unit tests or `tests/window.rs` through the CLI): port the assertions of `scripts/check_ui.py` that use `window_test` (invalid row error, empty buttons error, headers/columns mismatch error, multi-step flow with state/rows/selection, the desktop history example flow if it does not need AppKit-only behaviour). On macOS these tests exercise AppKit test mode; elsewhere the headless backend — same expected values.

### Task 3: Browser window backend

**Files:** new `src/ui/browser.rs` (or `src/ui_browser.rs`), page assets as `include_str!` files under `src/ui/` (HTML, CSS, JS), `src/ui.rs` dispatch.

Requirements:
1. `window(config, handler)` on non-macOS uses the browser backend. On macOS it uses AppKit unless `TAI_WINDOW=browser` is set (so the backend is testable on the Mac).
2. Server: bind `127.0.0.1:0`, token = 16 random bytes from the OS (`/dev/urandom` on Unix; on Windows use `BCryptGenRandom` via a tiny FFI declaration, or derive from `std::collections::hash_map::RandomState` + time + pid hashed with sha2 — pick one, justify in a comment; must be unpredictable to other local users). Print `Tai window http://127.0.0.1:PORT/?t=TOKEN` to stderr; open the browser (`open` / `xdg-open` / `cmd /C start ""`) unless `TAI_NO_BROWSER=1`; failure to open is not an error.
3. Routes (all require `t` token query param or `X-Tai-Token` header, and exact Host): `GET /` page; `GET /app.js`, `GET /app.css`; `POST /event` JSON `{"action": label, "text": str, "row": int}` → runs the handler with the same event dict as AppKit (`action`, `text`, `selected`, `state`) and returns the view update JSON (`message`, optional `text`, `rows` as rendered cells, `headers`, `buttons`); `POST /close` → `window()` returns the last handler result. First page load triggers the `open` action exactly like AppKit startup. Unknown path 404, bad token or Host 403, body > 64 KiB 413, wrong method 405.
4. Page: title, label, text input (placeholder), up to 4 buttons, message area, table (headers, click selects a row), Close button. Enter in the input clicks the first button. Plain JS, no external resources, works in current Chrome/Firefox/Edge/Safari. Thai text must render (UTF-8 everywhere).
5. Tests through real TCP against the server with `TAI_WINDOW=browser TAI_NO_BROWSER=1` (spawn `tai run` on a small script, read the URL from stderr): 403 on wrong token, 403 on wrong Host, `open` event result on first `/event` with action `open` or page load, a button click updates message and rows, row selection reaches the handler as `selected`, `/close` makes the process exit 0 and print the handler's final value if the script prints it. Use a timeout so a hung server fails the test instead of hanging CI.

### Task 4: SQLite on every OS

**Files:** `Cargo.toml`, `Cargo.lock`, `src/sqlite.rs`.

Requirements:
1. `[target.'cfg(not(target_os = "macos"))'.dependencies] libsqlite3-sys = { version = "<latest 0.3x>", features = ["bundled"] }`; macOS keeps linking the system `sqlite3` via `#[link(name = "sqlite3")]`, which becomes `#[cfg_attr(target_os = "macos", link(name = "sqlite3"))]`; on other targets reference the crate (`use libsqlite3_sys as _;`) so its static library is linked. Keep the existing `extern "C"` declarations (do not rewrite sqlite.rs onto the crate's API).
2. The native `tai build` path embeds `sqlite.rs` source (`include_str!` in compiler.rs); make sure the embedded copy still compiles for macOS native builds (the cfg attributes must be valid there) and that Task 1's guard prevents non-macOS native builds with SQLite.
3. Verify: host tests (`tests/sqlite.rs`, `scripts/check_sqlite.py` with a release build) pass; `cargo check --target x86_64-unknown-linux-gnu` resolves the dependency (it may fail only in the libsqlite3-sys build script because no cross C toolchain exists locally — if so, report that exact error; the real check is CI).

### Task 5: Golden outputs for deterministic examples

**Files:** new `tests/examples.rs`, new `tests/golden/<name>.txt`.

Requirements:
1. Pick every example in `examples/` that terminates on its own, needs no network/browser/window/GPU, and prints deterministic output (at least: fibonacci, math, collections, stats, dataframe, sqlite (temp db path if it takes one), join, tensor, autograd if deterministic with `seed`). Record their current macOS output as golden files.
2. The test runs `tai run examples/<name>.tai` from the repo root and compares stdout to the golden file after normalising `\r\n` → `\n`. Floating-point lines may differ in the last digits across OSes — if an example prints floats, compare those tokens with relative tolerance 1e-9 (f64) / 1e-5 (f32-derived values) via a small tokenizer, else exact.
3. Fails with a readable diff (first differing line).

### Task 6: Docs for platforms

**Files:** `README.md`, `DEVELOP-TH.md`.

Requirements (Thai, matching existing style): a short "ระบบที่รองรับ" section — macOS, Linux and Windows run the same core; `window()` opens a browser page outside macOS (`TAI_NO_BROWSER=1`, `TAI_WINDOW=browser`); Metal GPU macOS only (`device="auto"` uses CPU elsewhere); native `tai build` of SQLite/window programs macOS only for now; how to run checks for other targets locally (`cargo check --target ...`) and that CI runs the three OSes. Update DEVELOP-TH.md §6 test loop accordingly. Do not change the version number.
