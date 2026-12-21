# Tai `tai build` Two Modes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `tai build` makes a self-contained executable without Rust (embed mode, default) on macOS/Linux/Windows; `--native` keeps the rustc path.

**Architecture:** A versioned, hash-checked payload of the program's source files is injected into a copy of the running `tai` executable as a `taiapp` section via the `libsui` crate; `main()` checks for that section first and, if present, runs the payload with all argv passed to the script.

**Tech Stack:** Rust 2024, existing crates + `libsui` (MIT, denoland/sui).

Spec: `docs/superpowers/specs/2026-12-22-tai-build-modes-design.md` (Thai). Read it.

## Global Constraints

- Only new dependency: `libsui` (latest 0.16.x). If it cannot do what is needed on a platform, stop and report (BLOCKED) instead of hand-rolling binary patching.
- Payload format v1 exactly as in the spec: magic `TAIPAYLOAD1`, file count, per file (name length, UTF-8 name, source length, source), SHA-256 trailer. All lengths bounds-checked before allocation; no panics on any input.
- Display names in the payload are relative to the main file's directory, never absolute build-machine paths.
- Embedded program: argv after argv[0] go to the script unchanged; the `tai` CLI never interprets them.
- Corrupt payload → stderr `error: embedded program is corrupt`, exit 1.
- Error messages: English, lower-case start, no trailing period (existing style).
- Existing build rules stay: never overwrite an existing output, stage in a private dir next to the output then publish, refuse symlinks.
- macOS behaviour of `--native` and `--app` unchanged apart from the new flag; `python3 scripts/check_ui.py ./target/release/tai` must pass.
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `bash scripts/check_targets.sh` clean; host `cargo test --locked` green (currently 115).
- Commits end with a blank line + `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; never add `.superpowers/` or `target/`.

---

### Task 1: Payload format and embedded-program startup

**Files:**
- Create: `src/embed.rs` (payload encode/decode, section read via libsui, `run_embedded`)
- Modify: `src/modules.rs` (add `sources(path) -> R<Vec<(String, String)>>` returning display name + source in expand order, sharing the expand walk), `src/main.rs` (`main()` checks for embedded payload before `cli()`), `Cargo.toml`/`Cargo.lock` (libsui)
- Test: unit tests in `src/embed.rs`

**Interfaces produced:**
- `embed::encode(files: &[(String, String)]) -> Vec<u8>`
- `embed::decode(bytes: &[u8]) -> R<Vec<(String, String)>>`
- `embed::block(files: &[(String, String)]) -> R<Block>` — parses each file, drops imports, enforces the module rule (non-main files: defs/structs/imports only), concatenates in order; result equals `modules::load` for the same program
- `embed::load_self() -> Option<R<Vec<(String, String)>>>` — `None` when the running executable has no `taiapp` section
- `modules::sources(path: &str) -> R<Vec<(String, String)>>`

- [ ] Write failing unit tests: round trip; Thai text; empty-file program; every truncation of a valid payload fails cleanly; flipping any single byte fails (hash or structure); a length field claiming 2^60 fails without allocating; `block(sources(p))` equals `modules::load(p)` for a multi-file fixture with imports (compare via Debug of the Block).
- [ ] Implement; `main()` runs the embedded program with `Vm` args = all argv after argv[0] when `load_self()` is `Some`.
- [ ] Verify fmt/clippy/check_targets/tests; commit.

### Task 2: `tai build` embed mode (default) and `--native`

**Files:**
- Modify: `src/compiler.rs` (`command`: parse `--native`; embed path builds payload from `modules::sources`, copies `current_exe`, injects with libsui into the staged file, macOS ad-hoc re-sign as libsui requires; `.exe` default/extension on Windows; `--app` both modes; cache key includes mode + SHA-256 of `current_exe`), `src/main.rs` (usage text), `tests/build.rs` (existing native-specific tests gain `--native`; new embed tests)
- Interfaces consumed: Task 1's `embed::encode`, `modules::sources`.

- [ ] Failing tests in `tests/build.rs`:
  - embed build of a two-file program with `import`, then move/copy the output to a fresh temp dir (no sources there) and run it: correct output.
  - argv passthrough: the built program prints `args()`; run with `--version build -x ไทย` → exactly those four strings.
  - built program with a runtime error exits 1 with the same stderr as `tai run`.
  - existing output path is refused; `-o` missing → error; unknown option → error.
  - macOS: `codesign --verify --strict` succeeds on the embed output (cfg macOS).
  - Windows (cfg windows): output without extension gets `.exe`.
  - `--native` keeps every existing native test passing.
- [ ] Implement; update `--app` to accept embed mode and keep `check_ui.py` passing.
- [ ] Verify all checks + `python3 scripts/check_ui.py ./target/release/tai`; commit.

### Task 3: Parity with goldens and docs

**Files:**
- Modify: `tests/examples.rs` (for every golden example also `tai build` it in embed mode into a temp dir and compare the built program's output with the same golden, same tolerance/ignore rules), `README.md`, `DEVELOP-TH.md` (Thai: two build modes, when to use `--native`, `.exe`, codesign note), `src/main.rs` help text if not done.
- [ ] Failing test first (golden comparison for built programs), implement helper reuse (no copy-paste of the comparison logic).
- [ ] Docs; verify all checks; commit.
