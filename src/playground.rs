// Tai in a web page, as WebAssembly. The page gives a program as text and gets what it prints.
// It has no files, no network and no other programs, and it stops one by ending its worker.
use super::*;

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    /// Shows text that the program printed.
    fn tai_print(text: *const u8, len: usize);
    /// Milliseconds since some moment.
    fn tai_now() -> f64;
    /// Fills this room with bytes that nobody can guess.
    fn tai_random(to: *mut u8, len: usize);
}
pub struct Screen;
impl Write for Screen {
    fn write(&mut self, text: &[u8]) -> io::Result<usize> {
        // SAFETY: the page only reads the bytes before this returns.
        unsafe { tai_print(text.as_ptr(), text.len()) };
        Ok(text.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
pub fn random(bytes: &mut [u8]) {
    // SAFETY: the page writes as many bytes as there are, before this returns.
    unsafe { tai_random(bytes.as_mut_ptr(), bytes.len()) }
}
/// Milliseconds since the first call.
pub fn clock() -> f64 {
    thread_local! {
        static START: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
    }
    // SAFETY: it takes nothing and only gives a number.
    let now = unsafe { tai_now() };
    let start = START.get().unwrap_or(now);
    START.set(Some(start));
    now - start
}
/// Room for a text that the page writes before it calls `tai_run`.
#[unsafe(no_mangle)]
pub extern "C" fn tai_room(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}
/// Runs the program in this room, which it takes. The answer is the text of a mistake, with a
/// zero after it, or null.
/// # Safety
/// `text` is from `tai_room` with the same length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tai_run(text: *mut u8, len: usize, thai: bool) -> *const u8 {
    // SAFETY: as the page promises.
    let text = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(text, len)) };
    pool::own();
    let src = String::from_utf8_lossy(&text).into_owned();
    let Err(e) = run(&src, thai).and_then(|()| all_printed()) else {
        return std::ptr::null();
    };
    let _ = all_printed();
    let e = editor::render(&src, e);
    let mut e = if thai { speak::in_thai(&e) } else { e };
    e.push('\0');
    // The worker ends soon after this.
    e.leak().as_ptr()
}
fn run(src: &str, thai: bool) -> R<()> {
    let away = |line: &usize, n: &str| {
        let why = format!("{n} does not work on this page, install Tai to use it");
        Err(at_line(line, why))
    };
    let mut block = parse(src)?;
    if let Some((line, _)) = block.iter().find(|x| matches!(x.1, Stmt::Import(_))) {
        return away(line, "import");
    }
    names::alone(&mut block, std::iter::empty())?;
    arguments::settle(&mut block, &|_| None)?;
    for note in check::notes(&block, false)? {
        let note = if thai { speak::in_thai(&note) } else { note };
        let _ = writeln!(Screen, "note: {note}");
    }
    let mut missing = None;
    for (line, s) in &block {
        let own = |n: &str| {
            block
                .iter()
                .any(|(_, s)| matches!(s, Stmt::Def(x, _) if x == n))
        };
        compiler::calls_where(&vec![(*line, s.clone())], &mut |n| {
            let out = project::needs(n) || matches!(n, "input" | "read_async" | "window_test");
            if out && !own(n) {
                missing = Some((*line, n.to_owned()))
            }
            missing.is_some()
        });
    }
    if let Some((line, n)) = missing {
        return away(&line, &n);
    }
    let mut vm = Vm::default();
    vm.program(&block, false)
}
