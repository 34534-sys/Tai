// Text that a program must not show by mistake, such as a password, and random bytes that
// nobody can guess. Shared by the interpreter and native programs.
use super::{Direct, R, Rc, Value, allow};
use Value::{Int, Secret, String as Text};
use std::sync::atomic::{Ordering, compiler_fence};
/// A program may have its own type with this name, as it could before there was this one.
pub const TYPE: &str = "Secret";
/// How many bytes `secure_random` gives at once.
const MOST: i64 = 1 << 20;
/// The text of a `Secret`. Its bytes are gone when nobody has it any more. Only `reveal`
/// reads them.
pub struct Hidden(Vec<u8>);
impl Drop for Hidden {
    fn drop(&mut self) {
        wipe(&mut self.0)
    }
}
fn wipe(bytes: &mut [u8]) {
    for x in bytes {
        // SAFETY: a byte of the slice. Written like this because the compiler leaves out
        // writes that nobody reads.
        unsafe { std::ptr::write_volatile(x, 0) }
    }
    compiler_fence(Ordering::SeqCst)
}
/// Takes as long for any two texts of the same length, so that the time does not tell how much
/// of a guess is right.
fn same(a: &[u8], b: &[u8]) -> bool {
    let differ = |all, (x, y): (&u8, &u8)| std::hint::black_box(all | (x ^ y));
    a.len() == b.len() && a.iter().zip(b).fold(0, differ) == 0
}
impl PartialEq for Hidden {
    fn eq(&self, other: &Self) -> bool {
        same(&self.0, &other.0)
    }
}
pub fn signature(n: &str) -> Option<(&'static [&'static str], &'static str)> {
    Some(match n {
        "secret" | "secret_env" => (&["String"], TYPE),
        "reveal" => (&["Secret"], "String"),
        "same_secret" => (&["", ""], "Bool"),
        "secure_random" => (&["Int"], "Array<Int>"),
        _ => return None,
    })
}
/// The function itself.
pub fn direct(n: &str) -> Option<Direct> {
    Some(match n {
        "secret" => secret,
        "secret_env" => secret_env,
        "reveal" => reveal,
        "same_secret" => same_secret,
        "secure_random" => secure_random,
        _ => return None,
    })
}
#[cold]
fn misused(n: &str, args: &[Value]) -> String {
    let (types, _) = signature(n).expect("a function of this file");
    if types.len() != args.len() {
        return format!("{n} expects {} arguments", types.len());
    }
    let wrong = args.iter().zip(types).find_map(|(x, t)| x.check(t).err());
    wrong.unwrap_or_else(|| format!("invalid arguments to {n}"))
}
fn hidden(bytes: Vec<u8>) -> Value {
    Secret(Rc::new(Hidden(bytes)))
}
pub fn secret(args: &[Value]) -> R<Value> {
    match args {
        [Text(s)] => Ok(hidden(s.as_bytes().to_vec())),
        _ => Err(misused("secret", args)),
    }
}
pub fn secret_env(args: &[Value]) -> R<Value> {
    let [Text(name)] = args else {
        return Err(misused("secret_env", args));
    };
    if name.is_empty() || name.contains(['=', '\0']) {
        return Err("secret_env expects the name of an environment variable".into());
    }
    allow::secret(name)?;
    match std::env::var(name.as_str()) {
        Ok(s) => Ok(hidden(s.into_bytes())),
        Err(std::env::VarError::NotPresent) => {
            Err(format!("the environment variable {name} is not set"))
        }
        // Says nothing about what is in it.
        Err(_) => Err(format!("the environment variable {name} is not UTF-8 text")),
    }
}
pub fn reveal(args: &[Value]) -> R<Value> {
    match args {
        [Secret(s)] => {
            let text = std::str::from_utf8(&s.0).expect("made from a text");
            Ok(Text(text.into()))
        }
        _ => Err(misused("reveal", args)),
    }
}
pub fn same_secret(args: &[Value]) -> R<Value> {
    fn bytes(x: &Value) -> R<&[u8]> {
        match x {
            Secret(s) => Ok(&s.0),
            Text(s) => Ok(s.as_bytes()),
            x => Err(format!(
                "same_secret expects Secret or String, got {}",
                x.ty()
            )),
        }
    }
    match args {
        [a, b] => Ok(Value::Bool(same(bytes(a)?, bytes(b)?))),
        _ => Err(misused("same_secret", args)),
    }
}
pub fn secure_random(args: &[Value]) -> R<Value> {
    let [Int(count)] = args else {
        return Err(misused("secure_random", args));
    };
    if !(0..=MOST).contains(count) {
        return Err(format!(
            "secure_random gives 0 to {MOST} bytes, not {count}"
        ));
    }
    let mut bytes = vec![0; *count as usize];
    fill(&mut bytes).map_err(|e| format!("secure_random: {e}"))?;
    let all = bytes.iter().map(|x| i64::from(*x)).collect();
    Ok(Value::Array(Rc::new(super::Buffer::Int(all))))
}
#[cfg(unix)]
fn fill(bytes: &mut [u8]) -> R<()> {
    use std::io::Read;
    let file = std::fs::File::open("/dev/urandom");
    let done = file.and_then(|mut f| f.read_exact(bytes));
    done.map_err(|e| e.to_string())
}
#[cfg(windows)]
fn fill(bytes: &mut [u8]) -> R<()> {
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(which: *mut u8, to: *mut u8, count: u32, flags: u32) -> i32;
    }
    /// The one that the system prefers.
    const PREFERRED: u32 = 2;
    // SAFETY: it writes as many bytes as there are, which is no more than `MOST`.
    let status = unsafe {
        let count = bytes.len() as u32;
        BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), count, PREFERRED)
    };
    match status {
        0 => Ok(()),
        x => Err(format!("the system gave none ({x:#x})")),
    }
}
#[cfg(not(any(unix, windows)))]
fn fill(_: &mut [u8]) -> R<()> {
    Err("a web page has no random bytes for Tai".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_text_goes_away() {
        let mut bytes = b"hunter2".to_vec();
        wipe(&mut bytes);
        assert_eq!(bytes, [0; 7]);
        assert!(same(b"ab", b"ab") && !same(b"ab", b"bb") && !same(b"ab", b"aa"));
        assert!(!same(b"", b"a") && same(b"", b""));
    }
}
