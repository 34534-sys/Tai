// Packages in a process of their own: `separate = true` in tai.toml.
//
// The program gets a stand-in for every function of such a package. It sends the arguments to
// another process of Tai, which has the real functions and is behind the wall of
// `sandbox.rs` with no more than the permissions of the package. A mistake in Tai that such a
// package finds is then a mistake in that process, which has no secrets, files or variables of
// the program. Only data goes through: what comes back is read like a file from a stranger.
use super::*;

/// What a stand-in calls. No program can write this name.
pub const CALL: &str = "separate#call";
/// The most bytes of one call or answer.
#[cfg(target_os = "macos")]
const MOST: u64 = 1 << 30;
/// How deep lists may be in lists.
const DEEP: usize = 100;

/// A package with all that its process needs, as in a built program.
pub struct Package {
    pub name: String,
    pub files: Vec<(String, String)>,
}
pub fn signature(n: &str) -> Option<(&'static [&'static str], &'static str)> {
    (n == CALL).then_some((&["String", "String", "Array"], ""))
}
pub fn direct(n: &str) -> Option<Direct> {
    (n == CALL).then_some(call as Direct)
}
/// The stand-ins for the functions of a file.
pub fn stand_ins(package: &str, block: Block) -> Block {
    let text = |s: &str| Expr::Lit(Value::String(s.into()));
    let nowhere = Rc::new(ModuleSource {
        name: String::new(),
        text: String::new(),
    });
    let one = |(line, s)| match s {
        Stmt::Def(n, mut f) if !n.contains('#') => {
            let args = f.0.iter().map(|x| Expr::Name(Word::from(&*x.0)));
            let args = vec![text(package), text(&n), Expr::Array(args.collect())];
            f.2 = vec![(line, Stmt::Return(Expr::Call(Word::from(CALL), args)))];
            // The process says itself where a mistake is, see `Function::annotate`.
            f.3 = Some(nowhere.clone());
            Some((line, Stmt::Def(n, f)))
        }
        Stmt::Struct(..) => Some((line, s)),
        _ => None,
    };
    block.into_iter().filter_map(one).collect()
}
/// Whether a program has such packages.
pub fn needed(block: &Block) -> bool {
    compiler::calls(block, &[CALL])
}

fn number(n: usize, out: &mut Vec<u8>) {
    out.extend((n as u64).to_le_bytes())
}
fn write(x: &Value, deep: usize, out: &mut Vec<u8>) -> R<()> {
    if deep > DEEP {
        return Err("too many lists in lists for a separate package".into());
    }
    let bytes = |tag: u8, all: &[u8], out: &mut Vec<u8>| {
        out.push(tag);
        out.extend(all)
    };
    match x {
        Value::Unit => out.push(0),
        Value::Missing => out.push(1),
        Value::Bool(x) => bytes(2, &[*x as u8], out),
        Value::Int(x) => bytes(3, &x.to_le_bytes(), out),
        Value::F64(x) => bytes(4, &x.to_bits().to_le_bytes(), out),
        Value::F32(x) => bytes(5, &x.to_bits().to_le_bytes(), out),
        Value::String(s) => {
            out.push(6);
            number(s.len(), out);
            out.extend(s.as_bytes())
        }
        Value::Array(all) => {
            out.push(7);
            number(all.len(), out);
            for x in all.iter() {
                write(&x, deep + 1, out)?
            }
        }
        Value::Dict(all) => {
            out.push(8);
            number(all.iter().count(), out);
            for (k, x) in all.iter() {
                number(k.len(), out);
                out.extend(k.as_bytes());
                write(x, deep + 1, out)?
            }
        }
        _ => {
            return Err(format!(
                "a separate package takes and gives only numbers, text, Bool, na(), Array and Dict, not {}",
                x.ty()
            ));
        }
    }
    Ok(())
}
/// Reads bytes of somebody who may lie about everything.
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n).ok_or_else(wrong)?;
        self.0 = rest;
        Ok(head)
    }
    fn number(&mut self) -> R<u64> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().map_err(|_| wrong())?,
        ))
    }
    /// How many things follow, each of at least one byte.
    fn count(&mut self) -> R<usize> {
        let n = usize::try_from(self.number()?).map_err(|_| wrong())?;
        if n > self.0.len() {
            return Err(wrong());
        }
        Ok(n)
    }
    fn text(&mut self) -> R<&'a str> {
        let n = self.count()?;
        std::str::from_utf8(self.take(n)?).map_err(|_| wrong())
    }
    fn value(&mut self, deep: usize) -> R<Value> {
        if deep > DEEP {
            return Err(wrong());
        }
        Ok(match self.take(1)?[0] {
            0 => Value::Unit,
            1 => Value::Missing,
            2 => Value::Bool(self.take(1)?[0] != 0),
            3 => Value::Int(self.number()? as i64),
            4 => Value::F64(f64::from_bits(self.number()?)),
            5 => {
                let bytes = self.take(4)?.try_into().map_err(|_| wrong())?;
                Value::F32(f32::from_bits(u32::from_le_bytes(bytes)))
            }
            6 => Value::String(self.text()?.into()),
            7 => {
                let n = self.count()?;
                let all = (0..n)
                    .map(|_| self.value(deep + 1))
                    .collect::<R<Vec<_>>>()?;
                Value::Array(Rc::new(all.into()))
            }
            8 => {
                let mut all = Fields::with_room(0);
                for _ in 0..self.count()? {
                    let key = shared(self.text()?);
                    all.insert(key, self.value(deep + 1)?);
                }
                Value::Dict(Rc::new(all))
            }
            _ => return Err(wrong()),
        })
    }
}
fn wrong() -> String {
    "a separate package gave an answer that makes no sense".into()
}
/// The packages as text, for a built program.
pub fn written(all: &[Package]) -> Vec<(String, String)> {
    let one = |p: &Package| {
        let bytes = embed::encode(&p.files);
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        (embed::SEPARATE.to_owned(), format!("{}\n{hex}", p.name))
    };
    all.iter().map(one).collect()
}
pub fn read(text: &str) -> R<Package> {
    let wrong = || "payload has a wrong package".to_string();
    let (name, hex) = text.split_once('\n').ok_or_else(wrong)?;
    if hex.len() % 2 != 0 || !hex.is_ascii() {
        return Err(wrong());
    }
    let byte = |at| u8::from_str_radix(&hex[at..at + 2], 16).map_err(|_| wrong());
    let bytes = (0..hex.len()).step_by(2).map(byte).collect::<R<Vec<_>>>()?;
    let (name, files) = (name.to_owned(), embed::decode(&bytes)?);
    Ok(Package { name, files })
}

#[cfg(not(target_os = "macos"))]
mod process {
    use super::*;
    fn missing<T>() -> R<T> {
        Err("separate packages do not work on this system yet, only on a Mac".into())
    }
    /// Every program comes here, also one without such packages.
    pub fn start(packages: &[Package]) -> R<()> {
        if packages.is_empty() {
            return Ok(());
        }
        missing()
    }
    pub fn ask(_: &str, _: &[u8]) -> R<Vec<u8>> {
        missing()
    }
    pub fn asked() -> bool {
        false
    }
    pub fn serve() -> R<()> {
        missing()
    }
}
#[cfg(target_os = "macos")]
mod process {
    use super::*;
    use std::{
        io::{ErrorKind, Read, Write},
        os::{
            fd::{AsFd, OwnedFd},
            unix::net::UnixStream,
        },
        process::{Command, Stdio},
        sync::{Mutex, PoisonError, mpsc},
    };
    /// Tells a new process what it is.
    const ROLE: &str = "TAI_SEPARATE";
    /// What a package may know of the environment. The rest may have secrets.
    const KEPT: [&str; 5] = ["HOME", "TMPDIR", "LANG", "TAI_LANG", "TAI_JIT"];
    static ALL: Mutex<Vec<(String, UnixStream)>> = Mutex::new(vec![]);

    fn send(to: &mut UnixStream, bytes: &[u8]) -> std::io::Result<()> {
        if bytes.len() as u64 > MOST {
            return Err(ErrorKind::FileTooLarge.into());
        }
        to.write_all(&(bytes.len() as u64).to_le_bytes())?;
        to.write_all(bytes)
    }
    fn receive(from: &mut UnixStream) -> std::io::Result<Vec<u8>> {
        let mut size = [0; 8];
        from.read_exact(&mut size)?;
        let size = u64::from_le_bytes(size);
        if size > MOST {
            return Err(ErrorKind::InvalidData.into());
        }
        // It grows with what really comes.
        let mut bytes = vec![];
        from.take(size).read_to_end(&mut bytes)?;
        match bytes.len() as u64 == size {
            true => Ok(bytes),
            false => Err(ErrorKind::UnexpectedEof.into()),
        }
    }
    /// Starts all of them. It must happen before this process is behind a wall itself.
    pub fn start(packages: &[Package]) -> R<()> {
        for p in packages {
            let fail = |e: std::io::Error| format!("separate package {}: {}", p.name, reason(&e));
            let (mut own, other) = UnixStream::pair().map_err(fail)?;
            let kept = KEPT.iter().filter_map(|n| Some((n, std::env::var_os(n)?)));
            // The end of `own` ends that process, so nobody has to wait for it.
            Command::new(std::env::current_exe().map_err(fail)?)
                .env_clear()
                .envs(kept)
                .env(ROLE, "1")
                .stdin(Stdio::from(OwnedFd::from(other)))
                .spawn()
                .map_err(fail)?;
            send(&mut own, &embed::encode(&p.files)).map_err(fail)?;
            answer(receive(&mut own).map_err(|_| ended(&p.name))?)
                .map_err(|e| format!("separate package {}: {e}", p.name))?;
            let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
            all.push((p.name.clone(), own))
        }
        Ok(())
    }
    fn ended(name: &str) -> String {
        format!("the process of package {name} ended")
    }
    /// The first byte says whether the rest is an error.
    fn answer(mut bytes: Vec<u8>) -> R<Vec<u8>> {
        match bytes.first() {
            Some(0) => {
                bytes.remove(0);
                Ok(bytes)
            }
            Some(1) => Err(String::from_utf8_lossy(&bytes[1..]).into_owned()),
            _ => Err(wrong()),
        }
    }
    pub fn ask(name: &str, question: &[u8]) -> R<Vec<u8>> {
        let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
        let one = all.iter_mut().find(|x| x.0 == name);
        let (_, stream) = one.ok_or_else(|| {
            format!("package {name} is separate, which works with tai run, tai test and tai build")
        })?;
        send(stream, question).map_err(|_| ended(name))?;
        answer(receive(stream).map_err(|_| ended(name))?)
    }
    pub fn asked() -> bool {
        std::env::var_os(ROLE).is_some()
    }
    /// The other side.
    pub fn serve() -> R<()> {
        let end = std::io::stdin().as_fd().try_clone_to_owned();
        let mut out = UnixStream::from(end.map_err(|e| e.to_string())?);
        let mut from = out.try_clone().map_err(|e| e.to_string())?;
        let (give, questions) = mpsc::channel();
        let listen = move || {
            while let Ok(x) = receive(&mut from) {
                if give.send(x).is_err() {
                    break;
                }
            }
            // The program ended, maybe in the middle of a call.
            measure::give_up("")
        };
        std::thread::Builder::new()
            .spawn(listen)
            .map_err(|e| e.to_string())?;
        let mut reply = |x: R<Vec<u8>>| {
            let (first, rest) = match x {
                Ok(bytes) => (0, bytes),
                Err(e) => (1, e.into_bytes()),
            };
            send(&mut out, &[&[first][..], &rest].concat()).map_err(|e| e.to_string())
        };
        let mut vm = Vm::default();
        let first = questions.recv().map_err(|e| e.to_string())?;
        let ready = embed::decode(&first).and_then(|files| {
            let program = embed::open(&files)?;
            if program.options.no_jit {
                jit::forbid()
            }
            let rules = program.rules.map(|x| (x, "".into()));
            sandbox::enter(rules, &program.block)?;
            vm.program(&program.block, false)
        });
        let stop = ready.is_err();
        reply(ready.map(|()| vec![]))?;
        while let (false, Ok(question)) = (stop, questions.recv()) {
            let done = one(&mut vm, &question);
            // Before the program prints something after it.
            let done = all_printed().and(done);
            reply(done)?
        }
        Ok(())
    }
    fn one(vm: &mut Vm, question: &[u8]) -> R<Vec<u8>> {
        let mut r = Reader(question);
        let (_, name) = (r.text()?, r.text()?);
        let Value::Array(args) = r.value(0)? else {
            return Err(wrong());
        };
        // Its name if a package of this package has the same.
        let whole = format!("lib.{name}");
        let name = match vm.functions.contains_key(&whole) {
            true => &whole,
            false => name,
        };
        let args: Vec<_> = args.iter().collect();
        let x = vm.call_values(&Word::from(name), &args)?;
        let mut out = vec![];
        write(&x, 0, &mut out)?;
        Ok(out)
    }
}
pub use process::{asked, serve, start};

fn call(v: &[Value]) -> R<Value> {
    let [Value::String(package), Value::String(name), args] = v else {
        return Err(format!("invalid arguments to {CALL}"));
    };
    let mut question = vec![];
    for text in [package, name] {
        number(text.len(), &mut question);
        question.extend(text.as_bytes())
    }
    write(args, 0, &mut question)?;
    // What the package prints comes after what was printed until now.
    all_printed()?;
    let answer = process::ask(package, &question)?;
    let mut r = Reader(&answer);
    let x = r.value(0)?;
    match r.0.is_empty() {
        true => Ok(x),
        false => Err(wrong()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_program_without_them_starts_on_every_system() {
        assert_eq!(super::start(&[]), Ok(()));
    }
    #[test]
    fn values_come_back_the_same() {
        let mut vm = Vm::default();
        vm.execute(
            "x = {\"a\": [1, 2], \"b\": [1.5, na()], \"ก\": [\"x\", true, {}], \"n\": 0.1 + 0.2}",
            false,
        )
        .unwrap();
        let x = vm.eval(&Expr::Name(Word::from("x"))).unwrap();
        let mut bytes = vec![];
        write(&x, 0, &mut bytes).unwrap();
        assert!(Reader(&bytes).value(0).unwrap() == x);
        // Every shorter one is refused, and none asks for much memory.
        for end in 0..bytes.len() {
            assert!(Reader(&bytes[..end]).value(0).is_err(), "{end}")
        }
        let huge = [&[7][..], &u64::MAX.to_le_bytes()].concat();
        assert!(Reader(&huge).value(0).is_err());
        let deep = [7, 1, 0, 0, 0, 0, 0, 0, 0].repeat(5000);
        assert!(Reader(&deep).value(0).is_err());
    }
}
