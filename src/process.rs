// Start another program without a shell: every argument arrives exactly as written.
// Shared by the interpreter and native programs.
use super::*;
use Value::{Array, Int, String as Text};
use std::{
    io::{self, Read},
    process::{Command, ExitStatus, Stdio},
};
// Per stream. Larger results belong in a file.
const LIMIT: u64 = 64 << 20;
pub fn signature(name: &str) -> Option<(&'static [&'static str], &'static str)> {
    Some(match name {
        "run" => (&["String", "Array"], "Dict"),
        "run_live" => (&["String", "Array"], "Int"),
        _ => return None,
    })
}
fn code(status: ExitStatus) -> i64 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return 128 + i64::from(signal);
    }
    status.code().map_or(-1, i64::from)
}
fn reason(e: io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => "program not found".into(),
        io::ErrorKind::PermissionDenied => "permission denied".into(),
        _ => e.to_string(),
    }
}
fn capture(mut command: Command) -> Result<Value, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(reason)?;
    // Read both pipes at once: a child blocks when either one fills up.
    let (send, receive) = std::sync::mpsc::channel();
    let pipes: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().ok_or("no output pipe")?),
        Box::new(child.stderr.take().ok_or("no error pipe")?),
    ];
    for (i, pipe) in pipes.into_iter().enumerate() {
        let send = send.clone();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let read = pipe.take(LIMIT + 1).read_to_end(&mut bytes);
            let _ = send.send((i, read.map(|_| bytes)));
        });
    }
    let mut texts = [String::new(), String::new()];
    for _ in 0..2 {
        let (i, bytes) = receive.recv().map_err(|e| e.to_string())?;
        let failure = match bytes {
            Ok(bytes) if bytes.len() as u64 <= LIMIT => {
                texts[i] = String::from_utf8_lossy(&bytes).into_owned();
                continue;
            }
            Ok(_) => "output is larger than 64 MB, use run_live or write to a file".into(),
            Err(e) => e.to_string(),
        };
        let _ = child.kill();
        let _ = child.wait();
        return Err(failure);
    }
    let status = child.wait().map_err(reason)?;
    let [output, error] = texts.map(|s| Text(s.into()));
    Ok(Value::Dict(Rc::new(Fields::from([
        ("code".into(), Int(code(status))),
        ("output".into(), output),
        ("error".into(), error),
    ]))))
}
pub fn call(name: &str, args: &[Value]) -> R<Value> {
    let [program, list] = args else {
        return Err(format!("{name} expects 2 arguments"));
    };
    program.check("String")?;
    list.check("Array")?;
    let (Text(program), Array(list)) = (program, list) else {
        return Err(format!("invalid arguments for {name}"));
    };
    allow::run(program)?;
    if program.is_empty() {
        return Err(format!("{name}: : program not found"));
    }
    let mut command = Command::new(program.as_str());
    for x in list.iter() {
        let Text(s) = &x else {
            return Err(format!("{name} expects String arguments, got {}", x.ty()));
        };
        command.arg(s.as_str());
    }
    // Both may write to the same place.
    printed().map_err(|e| e.to_string())?;
    let done = if name == "run" {
        capture(command)
    } else {
        command.status().map(|s| Int(code(s))).map_err(reason)
    };
    done.map_err(|e| format!("{name}: {program}: {e}"))
}
