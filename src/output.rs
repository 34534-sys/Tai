/// What the program printed on its way to a file or another program. Every piece takes a call
/// of the system, so a program that prints much sends larger ones, each at most `LATE` after
/// its first line. The first lines go out one by one, and in a terminal all of them do.
struct Printed {
    text: Vec<u8>,
    /// How many lines went out alone.
    lines: u32,
    /// Whether lines may wait. None: nobody has asked yet what the output is.
    waits: Option<bool>,
    /// Whether a thread is there to send what waits.
    helped: bool,
    /// Why that thread could not.
    failed: Option<std::io::Error>,
}
static PRINTED: std::sync::Mutex<Printed> = std::sync::Mutex::new(Printed {
    text: vec![],
    lines: 0,
    waits: None,
    helped: false,
    failed: None,
});
impl Printed {
    const ALONE: u32 = 64;
    const ROOM: usize = 64 << 10;
    const LATE: std::time::Duration = std::time::Duration::from_millis(50);
    fn now() -> std::sync::MutexGuard<'static, Self> {
        let all = PRINTED.lock();
        all.unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn send(&mut self) -> std::io::Result<()> {
        use std::io::Write as _;
        if let Some(e) = self.failed.take() {
            return Err(e);
        }
        let mut out = screen();
        let done = out.write_all(&self.text).and_then(|()| out.flush());
        self.text.clear();
        // One long line should not keep its memory.
        self.text.shrink_to(2 * Self::ROOM);
        done
    }
    /// A line is there.
    fn line(&mut self) -> std::io::Result<()> {
        use std::io::IsTerminal as _;
        if self.lines < Self::ALONE {
            self.lines += 1;
            return self.send();
        }
        let waits = || !std::io::stdout().is_terminal();
        if !*self.waits.get_or_insert_with(waits) || self.text.len() >= Self::ROOM {
            return self.send();
        }
        if self.failed.is_some() || !self.helped && !self.help() {
            return self.send();
        }
        Ok(())
    }
    /// Starts the thread that sends what waits. It ends when nothing does.
    fn help(&mut self) -> bool {
        let work = || {
            loop {
                std::thread::sleep(Self::LATE);
                let mut all = Self::now();
                if all.text.is_empty() {
                    all.helped = false;
                    return;
                }
                if let Err(e) = all.send() {
                    all.failed = Some(e)
                }
            }
        };
        let new = std::thread::Builder::new().stack_size(64 << 10);
        self.helped = new.spawn(work).is_ok();
        self.helped
    }
}
fn print_values(values: &[Value]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut out = Printed::now();
    for (i, v) in values.iter().enumerate() {
        if i > 0 {
            out.text.push(b' ')
        }
        match v {
            Value::String(s) if s.len() >= Printed::ROOM => {
                out.send()?;
                screen().write_all(s.as_bytes())?
            }
            Value::String(s) => out.text.extend_from_slice(s.as_bytes()),
            v => write!(out.text, "{v}")?,
        }
    }
    out.text.push(b'\n');
    out.line()
}
/// Sends what waits. For the end of the program, and before something else writes to the same
/// output.
fn printed() -> std::io::Result<()> {
    let mut out = Printed::now();
    if out.text.is_empty() && out.failed.is_none() {
        return Ok(());
    }
    out.send()
}
/// Prints a question without a new line, where the answer goes behind it.
fn ask(question: &str) -> std::io::Result<()> {
    let mut out = Printed::now();
    out.text.extend_from_slice(question.as_bytes());
    if out.text.is_empty() {
        return Ok(());
    }
    out.send()
}
/// For a program that another one runs piece by piece: what to do with text for the screen, and
/// who answers `input`.
struct Instead {
    print: fn(&[u8]) -> std::io::Result<()>,
    answer: fn(&str) -> R<String>,
}
static INSTEAD: std::sync::OnceLock<Instead> = std::sync::OnceLock::new();
#[cfg(not(target_arch = "wasm32"))]
struct Screen(std::io::StdoutLock<'static>);
#[cfg(not(target_arch = "wasm32"))]
impl std::io::Write for Screen {
    fn write(&mut self, text: &[u8]) -> std::io::Result<usize> {
        match INSTEAD.get() {
            Some(x) => (x.print)(text).map(|()| text.len()),
            None => self.0.write(text),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}
/// Where a program prints.
#[cfg(not(target_arch = "wasm32"))]
fn screen() -> impl std::io::Write {
    Screen(std::io::stdout().lock())
}
#[cfg(target_arch = "wasm32")]
fn screen() -> impl std::io::Write {
    playground::Screen
}
