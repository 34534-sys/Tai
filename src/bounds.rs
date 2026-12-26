// `tai run --max-time 10 --max-memory 500 FILE.tai`: ends a program that needs too much.
//
// A thread looks a hundred times each second, so that the program itself does no more work
// than without. It may therefore get a little more than it is allowed.
use super::{R, measure, printed};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    /// Seconds.
    time: Option<f64>,
    /// Millions of bytes.
    memory: Option<f64>,
    /// Whether the operating system limits the program too.
    pub sandbox: bool,
}
/// Takes the options out of `tai run [OPTIONS] ...`, where they come first.
pub fn take(args: &mut Vec<String>) -> R<Bounds> {
    let mut all = Bounds::default();
    if args.first().is_none_or(|x| x != "run") {
        return Ok(all);
    }
    while let Some(name) = args.get(1).cloned() {
        let (place, what) = match name.as_str() {
            "--sandbox" => {
                all.sandbox = true;
                args.remove(1);
                continue;
            }
            "--max-time" => (&mut all.time, "seconds, such as 10"),
            "--max-memory" => (&mut all.memory, "MB, such as 500"),
            _ => break,
        };
        let x = args.get(2).and_then(|x| x.parse::<f64>().ok());
        let x = x.filter(|x| *x > 0. && *x < 1e9);
        *place = Some(x.ok_or_else(|| format!("{name} needs a number of {what}"))?);
        args.drain(1..3);
    }
    Ok(all)
}
impl Bounds {
    /// Starts to look. The time counts from now.
    pub fn watch(self) -> R<()> {
        if self.time.is_none() && self.memory.is_none() {
            return Ok(());
        }
        let start = Instant::now();
        // Without this number the limit would only look as if it worked.
        if self.memory.is_some() {
            measure::own_memory().ok_or("--max-memory does not work on this system")?;
        }
        let look = move || {
            loop {
                let mut wait = Duration::from_millis(10);
                if let Some(most) = self.time {
                    let left = most - start.elapsed().as_secs_f64();
                    if left <= 0. {
                        end(format!("stopped after {most} s, see --max-time"))
                    }
                    wait = wait.min(Duration::from_secs_f64(left))
                }
                if let Some(most) = self.memory
                    && measure::own_memory().is_some_and(|x| x > most * 1e6)
                {
                    end(format!(
                        "needs more than {most} MB of memory, see --max-memory"
                    ))
                }
                std::thread::sleep(wait)
            }
        };
        let new = std::thread::Builder::new().name("tai-bounds".into());
        let new = new.spawn(look).map(|_| ());
        new.map_err(|e| format!("cannot limit the program: {e}"))
    }
}
/// Ends the process as an error does. The program may hold the output or wait for whoever
/// reads it, so what it printed gets only a moment.
fn end(why: String) -> ! {
    let (done, wait) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().spawn(move || {
        let _ = printed();
        let _ = done.send(());
    });
    let _ = wait.recv_timeout(Duration::from_millis(200));
    // `eprintln!` would wait for a program that prints an error just now.
    measure::give_up(&format!("{}\n", crate::speak::error(&why)))
}
