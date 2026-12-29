// `--sandbox`: the operating system limits the process too, to what `[permissions]` allows.
//
// `allow.rs` asks before each file. If it forgets one, or if a mistake in Tai lets a program do
// what no program should, this wall still stands. There is no way back out of it. Where a system
// has none, the program does not start: nobody may believe in a limit that is not there.
use super::*;
#[cfg(any(target_os = "macos", test))]
use std::path::Path;
use std::path::PathBuf;

/// Limits this process, with nothing allowed if there are no rules. The program is read already.
/// `base` is the folder in which the names in the rules begin.
pub fn enter(rules: Option<(allow::Rules, PathBuf)>, block: &Block) -> R<()> {
    let (rules, base) = rules.unwrap_or_default();
    possible(&rules, block)?;
    allow::limit(rules, &base)?;
    lock()
}
/// Says before anything runs, and when a program is built, what will not work.
pub fn possible(rules: &allow::Rules, block: &Block) -> R<()> {
    if !cfg!(target_os = "macos") {
        return Err("--sandbox does not work on this system yet, only on a Mac".into());
    }
    if !rules.run.is_empty() {
        return Err("--sandbox cannot start other programs, remove run from [permissions]".into());
    }
    if compiler::calls(block, &["window", "window_test"]) {
        return Err("--sandbox cannot open windows yet, run it without --sandbox".into());
    }
    Ok(())
}
#[cfg(not(target_os = "macos"))]
fn lock() -> R<()> {
    Err("--sandbox does not work on this system yet, only on a Mac".into())
}
#[cfg(target_os = "macos")]
fn lock() -> R<()> {
    use std::ffi::{CStr, CString, c_char, c_int};
    unsafe extern "C" {
        // Apple calls it deprecated and has nothing else for a program that is no app bundle.
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
        fn sandbox_free_error(error: *mut c_char);
    }
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let text = profile(&allow::places(data::app_folder)?, &here)?;
    let text = CString::new(text).map_err(|_| "--sandbox: a name has a zero byte in it")?;
    let mut error = std::ptr::null_mut();
    // SAFETY: the text ends with a zero byte and lives through the call, and `error` is a place
    // for one pointer. Zero as flags means that the text is the profile itself.
    if unsafe { sandbox_init(text.as_ptr(), 0, &mut error) } == 0 {
        allow::walled(here);
        return Ok(());
    }
    let mut why = "no reason given".to_owned();
    if !error.is_null() {
        // SAFETY: the system gave a text that ends with a zero byte, which is freed once.
        unsafe {
            why = CStr::from_ptr(error).to_string_lossy().into_owned();
            sandbox_free_error(error)
        }
    }
    Err(format!("the system refused --sandbox: {}", why.trim()))
}
/// A text in the language of the profile.
#[cfg(any(target_os = "macos", test))]
fn quoted(path: &Path) -> R<String> {
    let text = path.to_str().ok_or("--sandbox: a name is not UTF-8")?;
    Ok(format!(
        "\"{}\"",
        text.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}
/// All that is not named is refused.
#[cfg(target_os = "macos")]
fn profile(places: &allow::Places, here: &Path) -> R<String> {
    let mut out = "(version 1)(deny default)(allow sysctl-read)".to_owned();
    out += "(allow file-read* (literal \"/dev/null\")(literal \"/dev/urandom\"))";
    for path in &places.read {
        out += &format!("(allow file-read* (subpath {}))", quoted(path)?)
    }
    for path in &places.write {
        let name = quoted(path)?;
        out += &format!("(allow file-write* (subpath {name}))");
        // SQLite keeps these next to a database while it changes it.
        if !path.is_dir() {
            let name = name.trim_end_matches('"');
            for end in ["-journal", "-wal", "-shm"] {
                out += &format!("(allow file-read* file-write* (literal {name}{end}\"))")
            }
        }
    }
    // To find where a file really is, the system looks at every folder and link on the way.
    let written: Vec<_> = places.written.iter().map(|x| here.join(x)).collect();
    let mut above: Vec<&Path> = here.ancestors().collect();
    for path in places.read.iter().chain(&places.write).chain(&written) {
        above.extend(path.ancestors())
    }
    // The system calls a link by the real name of the folder that it is in.
    let links = written.iter().flat_map(|x| x.ancestors()).filter_map(|x| {
        let folder = std::fs::canonicalize(x.parent()?).ok()?;
        Some(folder.join(x.file_name()?))
    });
    let links: Vec<_> = links.collect();
    above.extend(links.iter().map(|x| x.as_path()));
    above.sort();
    above.dedup();
    for path in above {
        out += &format!("(allow file-read-metadata (literal {}))", quoted(path)?)
    }
    // What the next run may do. The last rule that fits counts.
    out += "(deny file-write* (regex #\"\\.([tT][aA][iI]|[nN][oO][rR][aA])$\")";
    out += "(regex #\"/[tT][aA][iI]\\.([tT][oO][mM][lL]|[lL][oO][cC][kK])$\"))";
    if places.serve {
        out += "(allow network-bind network-inbound (local ip \"localhost:*\"))"
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    use std::fs;
    #[test]
    fn names_stay_names() {
        let odd = Path::new("/a\")(allow default)(\\b");
        assert_eq!(quoted(odd).unwrap(), r#""/a\")(allow default)(\\b""#);
    }
    #[cfg(target_os = "macos")]
    const ASKED: &str = "TAI_TEST_SANDBOX";
    /// Runs in a process of its own, which `the_wall_stands_alone` starts.
    #[cfg(target_os = "macos")]
    #[test]
    fn inside() {
        let Some(dir) = std::env::var_os(ASKED).map(PathBuf::from) else {
            return;
        };
        let rules = allow::Rules {
            read: vec!["in".into(), "out".into(), "via".into()],
            write: vec!["out".into()],
            ..allow::Rules::default()
        };
        enter(Some((rules, dir.clone())), &vec![]).unwrap();
        // Nothing here asks `allow`, as if Tai had forgotten to.
        let at = |name: &str| dir.join(name);
        assert_eq!(fs::read_to_string(at("in/a.txt")).unwrap(), "a");
        assert_eq!(fs::read_to_string(at("via/b.txt")).unwrap(), "b");
        fs::write(at("out/new.txt"), "x").unwrap();
        fs::rename(at("out/new.txt"), at("out/other.txt")).unwrap();
        let refused = |what: &str, x: std::io::Result<()>| {
            let e = x.expect_err(what);
            assert_eq!(
                e.kind(),
                std::io::ErrorKind::PermissionDenied,
                "{what}: {e}"
            )
        };
        for name in ["secret.txt", "in/link", "in/../secret.txt", "tai.toml"] {
            refused(name, fs::read(at(name)).map(|_| ()))
        }
        refused("list", fs::read_dir(&dir).map(|_| ()));
        refused("look", fs::metadata(at("secret.txt")).map(|_| ()));
        for name in [
            "secret.txt",
            "in/a.txt",
            "new.txt",
            "out/a.tai",
            "out/B.TAI",
            "out/tai.toml",
        ] {
            refused(name, fs::write(at(name), "x"))
        }
        refused("remove", fs::remove_file(at("in/a.txt")));
        refused("hard link", fs::hard_link(at("secret.txt"), at("out/hard")));
        refused("rename", fs::rename(at("out/other.txt"), at("out/c.tai")));
        fs::hard_link(at("in/a.txt"), at("out/hard")).expect_err("a second name to write to");
        let start = std::process::Command::new("/bin/echo").output();
        refused("start", start.map(|_| ()));
        let port = std::net::TcpListener::bind("127.0.0.1:0");
        refused("listen", port.map(|_| ()));
        let port: u16 = fs::read_to_string(at("in/port")).unwrap().parse().unwrap();
        let there = std::net::TcpStream::connect(("127.0.0.1", port));
        refused("connect", there.map(|_| ()));
        assert!(lock().is_err(), "a second profile");
        println!("all refused")
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn the_wall_stands_alone() {
        let dir = std::env::temp_dir().join(format!("tai-wall-{}", std::process::id()));
        for name in ["in", "out", "far/away"] {
            fs::create_dir_all(dir.join(name)).unwrap()
        }
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port().to_string();
        for (name, text) in [
            ("in/a.txt", "a"),
            ("far/away/b.txt", "b"),
            ("secret.txt", "s"),
            ("tai.toml", ""),
            ("in/port", &port),
        ] {
            fs::write(dir.join(name), text).unwrap()
        }
        use std::os::unix::fs::symlink;
        symlink("../secret.txt", dir.join("in/link")).unwrap();
        symlink("far/away", dir.join("via")).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "sandbox::tests::inside", "--nocapture"])
            .env(ASKED, &dir)
            .output()
            .unwrap();
        let _ = fs::remove_dir_all(&dir);
        let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && text.contains("all refused"),
            "{text}"
        );
    }
}
