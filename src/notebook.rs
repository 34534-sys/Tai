// `tai repl --json`: pieces of a program from another program, such as Jupyter. Every message
// is one line of JSON. They come in as
//
//     {"run": "x = 1\nx + 1"}    a piece, which can use all that the ones before it made
//     {"stop": true}             ends the piece that runs, all variables stay
//     {"answer": "Somsri"}       a line for `input`
//
// and go out as
//
//     {"print": "..."}           what the piece prints
//     {"value": "2"}             a value that no variable took, with "svg" if it is a chart
//     {"note": "..."}            something to know about it
//     {"ask": "Name? "}          `input` waits for an answer
//     {"error": "..."}           why the piece ended early
//     {"done": true}             the next piece can come
//
// Tai ends when nothing more can come in, also in the middle of a piece.
use super::*;
use std::{
    collections::HashSet,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, Sender, channel},
    },
};

static ON: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static ANSWERS: Mutex<Option<Receiver<Option<String>>>> = Mutex::new(None);
/// Whether somebody may stop the program and go on after that. Machine code only looks for
/// that if this is so.
pub fn on() -> bool {
    ON.load(Relaxed)
}
/// Where machine code sees whether to stop.
pub fn place() -> i64 {
    (&raw const STOP).addr() as i64
}
/// In every round of a loop and every call.
#[inline(always)]
pub fn look() -> R<()> {
    if STOP.load(Relaxed) {
        return Err(stopped());
    }
    Ok(())
}
#[cold]
fn stopped() -> String {
    support::fault::ALL[support::fault::STOP as usize].into()
}
fn say(parts: &[(&str, &str)]) -> io::Result<()> {
    let mut all = String::from("{");
    for (name, text) in parts {
        if all.len() > 1 {
            all.push(',')
        }
        data::quote(name, &mut all);
        all.push(':');
        data::quote(text, &mut all)
    }
    all.push_str("}\n");
    let mut out = io::stdout().lock();
    out.write_all(all.as_bytes())?;
    out.flush()
}
fn print(text: &[u8]) -> io::Result<()> {
    say(&[("print", &String::from_utf8_lossy(text))])
}
fn answer(question: &str) -> R<String> {
    let all = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    let all = all.as_ref().ok_or("input: nobody can answer")?;
    // An answer to an earlier question that was stopped.
    while all.try_recv().is_ok() {}
    look()?;
    say(&[("ask", question)]).map_err(|e| format!("input: {e}"))?;
    match all.recv() {
        Ok(Some(line)) => Ok(line),
        _ => Err(stopped()),
    }
}
/// Shows a value that nothing else uses.
pub fn show(x: &Value) -> R<()> {
    let text = x.show();
    let is_chart = matches!(x.part("tag"), Some(Value::String(t)) if t.as_str() == chart::TAG);
    let done = match is_chart.then(|| chart::draw(x)) {
        Some(Ok(svg)) => say(&[("value", &text), ("svg", &svg)]),
        _ => say(&[("value", &text)]),
    };
    done.map_err(|e| e.to_string())
}
pub fn note(text: &str) {
    let _ = say(&[("note", text)]);
}
/// Reads all that comes in, also while a piece runs.
fn listen(pieces: Sender<String>, answers: Sender<Option<String>>) {
    for line in io::stdin().lines() {
        let Ok(line) = line else { break };
        let message = data::json_decode(&[Value::String(line.as_str().into())]);
        let part = |name| match message.as_ref().ok()?.part(name)? {
            Value::String(s) => Some(s.to_string()),
            _ => None,
        };
        if let Some(src) = part("run") {
            let _ = pieces.send(src);
        } else if let Some(line) = part("answer") {
            let _ = answers.send(Some(line));
        } else if matches!(&message, Ok(m) if m.part("stop").is_some()) {
            STOP.store(true, Relaxed);
            let _ = answers.send(None);
        } else {
            let _ = say(&[(
                "error",
                "expected {\"run\": ...}, {\"stop\": true} or {\"answer\": ...}",
            )]);
        }
    }
    std::process::exit(0)
}
pub fn start() -> R<()> {
    ON.store(true, Relaxed);
    let _ = INSTEAD.set(Instead { print, answer });
    let (to, pieces) = channel();
    let (answers, from) = channel();
    *ANSWERS.lock().unwrap_or_else(PoisonError::into_inner) = Some(from);
    std::thread::spawn(|| listen(to, answers));
    let mut vm = Vm::default();
    for src in pieces {
        STOP.store(false, Relaxed);
        let done = vm.piece(&src);
        // What it printed comes before why it ended.
        if let Err(e) = done.and(all_printed()) {
            let _ = all_printed();
            say(&[("error", &speak::error(&editor::render(&src, e)))]).map_err(|e| e.to_string())?
        }
        // The only one that is no text.
        let mut out = io::stdout().lock();
        let done = out
            .write_all(b"{\"done\":true}\n")
            .and_then(|()| out.flush());
        done.map_err(|e| e.to_string())?
    }
    Ok(())
}
impl Vm {
    /// Runs a piece that may be a new version of an earlier one, so it can make functions and
    /// variables again.
    fn piece(&mut self, src: &str) -> R<()> {
        // Which variables does it make, if there are none before it?
        let block = parse(src)?;
        let mut used = HashSet::new();
        // They come back if the piece ends before it makes them.
        let mut old = vec![];
        for one in block.chunks(1) {
            compiler::variables(one, &mut |n| _ = used.insert(n.to_owned()));
            if let (_, Stmt::Bind(n, mutable, t, _)) = &one[0]
                && used.insert(n.name.to_string())
                && let Some(at) = self.search(&n.name)
            {
                // `x = x + 1` changes the one that is there, and so does `x = 1` with `var x`.
                if *mutable || !t.is_empty() || !self.stack[at].1.1 {
                    old.push(self.stack.remove(at))
                }
            }
        }
        let known = self.stack.iter().map(|(n, _)| n.clone()).collect();
        let done = parser::parse_after(src, known).and_then(|mut block| {
            self.same_types(&mut block)?;
            self.settle(&mut block)?;
            for (_, s) in &block {
                if let Stmt::Def(n, _) = s {
                    self.functions.remove(n);
                }
            }
            self.forget();
            self.program(&block, true)
        });
        for (n, x) in old {
            if self.search(&n).is_none() {
                self.stack.push((n, x))
            }
        }
        done
    }
    /// Leaves out the types that are there already. One with other fields cannot take the place
    /// of the first one, because there may be values and functions with that.
    fn same_types(&self, block: &mut Block) -> R<()> {
        let name = |n: &str| parser::case_of(n).map_or(n, |x| x.0).to_owned();
        let cases = |all: &mut dyn Iterator<Item = &String>, of: &str| {
            all.filter(|n| name(n) == of).count()
        };
        let mut same = HashSet::new();
        for (line, s) in block.iter() {
            let Stmt::Struct(n, fields) = s else { continue };
            let of = name(n);
            if !self.structs.keys().any(|x| name(x) == of) {
                continue;
            }
            let mut new = block.iter().filter_map(|(_, s)| match s {
                Stmt::Struct(n, _) => Some(n),
                _ => None,
            });
            let all_there = cases(&mut new, &of) == cases(&mut self.structs.keys(), &of);
            if !all_there || self.structs.get(n).is_none_or(|x| x.fields != *fields) {
                return Err(at_line(
                    line,
                    format!(
                        "'{of}' is there already and looks different, start again to change it"
                    ),
                ));
            }
            same.insert(n.clone());
        }
        block.retain(|(_, s)| !matches!(s, Stmt::Struct(n, _) if same.contains(n)));
        Ok(())
    }
}
