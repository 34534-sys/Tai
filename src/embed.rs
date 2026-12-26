use super::*;
use modules::Sources;
use sha2::{Digest, Sha256};

// A built program is a copy of the `tai` runtime with its sources in this section.
pub const SECTION: &str = "taiapp";
const MAGIC: &[u8] = b"TAIPAYLOAD1";
const HASH: usize = 32;

/// Payload v1: magic, file count, then per file the name and source, each as a
/// little-endian u64 length followed by UTF-8 bytes, closed by SHA-256 of all before it.
pub fn encode(files: &[(String, String)]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(files.len() as u64).to_le_bytes());
    for (name, src) in files {
        for part in [name, src] {
            out.extend_from_slice(&(part.len() as u64).to_le_bytes());
            out.extend_from_slice(part.as_bytes());
        }
    }
    let hash = Sha256::digest(&out);
    out.extend_from_slice(&hash);
    out
}

/// The name under which `[permissions]` of the project come before the files. No path that
/// `modules::sources` gives is only this and still has more files after it.
const RULES: &str = "[permissions]";
/// The same for what the files import, see `names::written`.
const IMPORTS: &str = "[imports]";
/// The same for how it runs, one word in a line.
const OPTIONS: &str = "[options]";
/// The same for each package with a process of its own.
pub const SEPARATE: &str = "[separate]";
/// Before the name of a file for which the program only has stand-ins. The package follows.
const STAND_IN: &str = "[stand-in]";
pub fn stand_in(package: &str, file: &str) -> String {
    format!("{STAND_IN}{package}|{file}")
}
fn stands_in(name: &str) -> Option<(&str, &str)> {
    name.strip_prefix(STAND_IN)?.split_once('|')
}
/// How a built program runs.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Options {
    pub sandbox: bool,
    pub no_jit: bool,
}
impl Options {
    fn written(self) -> Option<(String, String)> {
        let words = [(self.sandbox, "sandbox\n"), (self.no_jit, "no-jit\n")];
        let text: String = words.iter().filter(|x| x.0).map(|x| x.1).collect();
        (!text.is_empty()).then(|| (OPTIONS.to_owned(), text))
    }
    fn read(text: Option<&str>) -> R<Self> {
        let mut all = Self::default();
        for word in text.unwrap_or_default().lines() {
            match word {
                "sandbox" => all.sandbox = true,
                "no-jit" => all.no_jit = true,
                _ => return Err("payload has unknown options".into()),
            }
        }
        Ok(all)
    }
}
/// The same for a package with a process of its own.
pub fn without_jit(package: &mut separate::Package) {
    let options = Options {
        no_jit: true,
        ..Options::default()
    };
    package.files.splice(0..0, options.written());
}
/// Puts the options, the permissions, as they are written in tai.toml, and the imports before
/// the files of a program.
pub fn with_rules(
    options: Options,
    rules: Option<String>,
    (files, imports): Sources,
) -> Vec<(String, String)> {
    let rules = rules.map(|text| (RULES.to_owned(), text));
    let imports = (files.len() > 1).then(|| (IMPORTS.to_owned(), names::written(&imports)));
    let first = options.written().into_iter().chain(rules);
    first.chain(imports).chain(files).collect()
}
struct Parts<'a> {
    separate: Vec<&'a str>,
    options: Option<&'a str>,
    rules: Option<&'a str>,
    imports: Option<&'a str>,
    files: &'a [(String, String)],
}
fn parts(mut files: &[(String, String)]) -> Parts<'_> {
    let mut first = |wanted: &str| match files {
        [(name, text), rest @ ..] if name == wanted && !rest.is_empty() => {
            files = rest;
            Some(text.as_str())
        }
        _ => None,
    };
    let separate = std::iter::from_fn(|| first(SEPARATE)).collect();
    let (options, rules, imports) = (first(OPTIONS), first(RULES), first(IMPORTS));
    Parts {
        separate,
        options,
        rules,
        imports,
        files,
    }
}

// Reads from a slice that is never indexed past its end; every length is checked first.
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: u64) -> R<&'a [u8]> {
        let n = usize::try_from(n)
            .ok()
            .filter(|&n| n <= self.0.len())
            .ok_or("payload is truncated")?;
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }
    fn length(&mut self) -> R<u64> {
        let bytes = self.take(8)?;
        Ok(u64::from_le_bytes(
            bytes.try_into().map_err(|_| "payload is truncated")?,
        ))
    }
    fn text(&mut self) -> R<String> {
        let n = self.length()?;
        let bytes = self.take(n)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| "payload is not UTF-8".into())
    }
}

pub fn decode(bytes: &[u8]) -> R<Vec<(String, String)>> {
    if bytes.len() < MAGIC.len() + 8 + HASH {
        return Err("payload is truncated".into());
    }
    let (body, hash) = bytes.split_at(bytes.len() - HASH);
    if Sha256::digest(body).as_slice() != hash {
        return Err("payload hash does not match".into());
    }
    let mut r = Reader(body);
    if r.take(MAGIC.len() as u64)? != MAGIC {
        return Err("payload has an unknown format".into());
    }
    let count = r.length()?;
    // `tai build` always stores at least the main file.
    if count == 0 {
        return Err("payload has no files".into());
    }
    // Each file needs at least its two length fields, so a larger count cannot be real.
    if count > (r.0.len() / 16) as u64 {
        return Err("payload is truncated".into());
    }
    let mut files = Vec::with_capacity(count as usize);
    for _ in 0..count {
        files.push((r.text()?, r.text()?));
    }
    if !r.0.is_empty() {
        return Err("payload has trailing bytes".into());
    }
    Ok(files)
}

/// The program `modules::load` would build: each file parsed on its own with imports
/// dropped, modules limited to definitions, and blocks joined in order (main file last).
pub fn block(files: &[(String, String)]) -> R<Block> {
    let Parts { imports, files, .. } = parts(files);
    let imports = match imports {
        Some(text) => names::read(text)?,
        None => vec![names::File::default(); files.len()],
    };
    if imports.len() != files.len() {
        return Err("payload has wrong imports".into());
    }
    let (mut out, mut places) = (vec![], vec![]);
    for (i, (name, src)) in files.iter().enumerate() {
        let main = i + 1 == files.len();
        let parsed = if let Some((package, name)) = stands_in(name) {
            separate::stand_ins(package, module_block(name.to_owned(), src)?)
        } else if main {
            parse(src).map_err(|e| format!("{name}: {e}"))?
        } else {
            module_block(name.clone(), src)?
        };
        for (line, stmt) in parsed {
            if !matches!(stmt, Stmt::Import(_)) {
                places.push(i)
            }
            match stmt {
                Stmt::Import(_) => {}
                Stmt::Def(..) | Stmt::Struct(..) => out.push((line, stmt)),
                _ if !main => {
                    return Err(format!(
                        "{name}:{line}: modules accept definitions and imports only"
                    ));
                }
                _ => out.push((line, stmt)),
            }
        }
    }
    let main = files.last().map_or("", |f| &f.0);
    names::settle(&mut out, &imports, &places).map_err(|e| format!("{main}: {e}"))?;
    arguments::settle(&mut out, &|_| None).map_err(|e| format!("{main}: {e}"))?;
    Ok(out)
}

/// `None` when this executable carries no program, as for the plain `tai` command.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_self() -> Option<R<Vec<(String, String)>>> {
    match libsui::find_section(SECTION) {
        Ok(Some(bytes)) => Some(decode(bytes)),
        Ok(None) => None,
        // If the section lookup itself fails, fall back to the normal CLI rather than
        // report corruption: some hosts cannot inspect their own image (unreadable
        // executable, unusual loader), and refusing would break plain `tai` there.
        // A built program always finds its section, so it never takes this path.
        Err(_) => None,
    }
}

#[cfg(target_arch = "wasm32")]
pub fn load_self() -> Option<R<Vec<(String, String)>>> {
    None
}
#[cfg(target_arch = "wasm32")]
pub fn inject(_: Vec<u8>, _: Vec<u8>) -> R<Vec<u8>> {
    Err("a web page builds no programs".into())
}
/// A copy of the executable `exe` with `payload` in its `taiapp` section. On macOS
/// the result is signed again ad hoc, so it passes `codesign --verify --strict`.
#[cfg(not(target_arch = "wasm32"))]
pub fn inject(exe: Vec<u8>, payload: Vec<u8>) -> R<Vec<u8>> {
    let fail = |e: libsui::Error| format!("cannot embed the program: {e}");
    let mut out = vec![];
    if libsui::utils::is_macho(&exe) {
        let own = sign::fits(&exe);
        let new = libsui::Macho::from(exe).and_then(|m| m.write_section(SECTION, payload));
        new.and_then(|m| match own {
            true => m.build(&mut out),
            false => m.build_and_sign(&mut out),
        })
        .map_err(fail)?;
        if own {
            return sign::sign(out);
        }
    } else if libsui::utils::is_elf(&exe) {
        libsui::Elf::new(&exe)
            .append(SECTION, &payload, &mut out)
            .map_err(fail)?;
    } else if libsui::utils::is_pe(&exe) {
        libsui::PortableExecutable::from(&exe)
            .and_then(|p| p.write_resource(SECTION, payload))
            .and_then(|p| p.build(&mut out))
            .map_err(fail)?;
    } else {
        return Err("the tai runtime is not a supported executable".into());
    }
    Ok(out)
}

pub struct Program {
    pub options: Options,
    pub rules: Option<allow::Rules>,
    pub block: Block,
}
pub fn open(files: &[(String, String)]) -> R<Program> {
    let Parts { options, rules, .. } = parts(files);
    Ok(Program {
        options: Options::read(options)?,
        rules: rules.map(project::rules_from).transpose()?,
        block: block(files)?,
    })
}
/// Runs a built program the way `tai run MAIN ARGS...` would, with every argument
/// left for the script.
pub fn run(files: &[(String, String)], args: Vec<String>) -> R<()> {
    let main = files.last().map_or("main.tai", |(name, _)| name.as_str());
    // The names in the permissions begin where the program starts.
    let separate = parts(files).separate;
    let separate = separate.into_iter().map(separate::read);
    let separate = separate.collect::<R<Vec<_>>>()?;
    let Program {
        options,
        rules,
        block,
    } = open(files)?;
    if options.no_jit {
        jit::forbid()
    }
    separate::start(&separate)?;
    match rules {
        rules if options.sandbox => sandbox::enter(rules.map(|x| (x, "".into())), &block)?,
        Some(rules) => allow::limit(rules, "".as_ref())?,
        None => {}
    }
    run_block(&block, args, main).map_err(|e| match files.last() {
        Some((_, src)) => editor::render(src, e),
        None => e,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(n, s)| (n.to_string(), s.to_string()))
            .collect()
    }
    fn sealed(mut body: Vec<u8>) -> Vec<u8> {
        let hash = Sha256::digest(&body);
        body.extend_from_slice(&hash);
        body
    }
    fn sample() -> Vec<(String, String)> {
        files(&[
            ("lib/util.tai", "fn twice(x) = x * 2\n"),
            ("main.tai", "import util\nprint(twice(21))\n"),
        ])
    }

    #[test]
    fn round_trip() {
        let f = sample();
        let bytes = encode(&f);
        assert!(bytes.starts_with(b"TAIPAYLOAD1"));
        assert_eq!(decode(&bytes).unwrap(), f);
    }

    #[test]
    fn zero_files_is_corrupt() {
        assert!(decode(&encode(&[])).is_err());
    }

    #[test]
    fn thai_text_round_trips() {
        let f = files(&[("โมดูล/ไทย.tai", "print(\"สวัสดี ชาวโลก\")\n")]);
        assert_eq!(decode(&encode(&f)).unwrap(), f);
    }

    #[test]
    fn empty_file_program() {
        let f = files(&[("main.tai", "")]);
        assert_eq!(decode(&encode(&f)).unwrap(), f);
        assert!(block(&f).unwrap().is_empty());
    }

    #[test]
    fn every_truncation_fails() {
        let bytes = encode(&sample());
        for n in 0..bytes.len() {
            assert!(decode(&bytes[..n]).is_err(), "prefix of {n} bytes accepted");
        }
    }

    #[test]
    fn every_single_byte_flip_fails() {
        let bytes = encode(&sample());
        for i in 0..bytes.len() {
            for bit in [0x01, 0x80] {
                let mut b = bytes.clone();
                b[i] ^= bit;
                assert!(decode(&b).is_err(), "flip {bit:#x} at {i} accepted");
            }
        }
    }

    #[test]
    fn huge_lengths_fail_without_allocating() {
        let huge = (1u64 << 60).to_le_bytes();
        // A file count of 2^60.
        let mut count = b"TAIPAYLOAD1".to_vec();
        count.extend_from_slice(&huge);
        assert!(decode(&sealed(count)).is_err());
        // One file whose name claims 2^60 bytes.
        let mut name = b"TAIPAYLOAD1".to_vec();
        name.extend_from_slice(&1u64.to_le_bytes());
        name.extend_from_slice(&huge);
        name.extend_from_slice(b"x");
        assert!(decode(&sealed(name)).is_err());
        // One file whose source claims 2^60 bytes.
        let mut src = b"TAIPAYLOAD1".to_vec();
        src.extend_from_slice(&1u64.to_le_bytes());
        src.extend_from_slice(&1u64.to_le_bytes());
        src.extend_from_slice(b"m");
        src.extend_from_slice(&huge);
        src.extend_from_slice(b"x");
        assert!(decode(&sealed(src)).is_err());
        // Lengths near u64::MAX must not overflow offset arithmetic.
        let mut wrap = b"TAIPAYLOAD1".to_vec();
        wrap.extend_from_slice(&1u64.to_le_bytes());
        wrap.extend_from_slice(&u64::MAX.to_le_bytes());
        assert!(decode(&sealed(wrap)).is_err());
    }

    #[test]
    fn structure_is_checked_behind_a_valid_hash() {
        let mut bad_magic = b"TAIPAYLOAD2".to_vec();
        bad_magic.extend_from_slice(&0u64.to_le_bytes());
        assert!(decode(&sealed(bad_magic)).is_err());
        let mut trailing = encode(&sample());
        trailing.truncate(trailing.len() - 32);
        trailing.push(0);
        assert!(decode(&sealed(trailing)).is_err());
        let mut utf8 = b"TAIPAYLOAD1".to_vec();
        utf8.extend_from_slice(&1u64.to_le_bytes());
        utf8.extend_from_slice(&1u64.to_le_bytes());
        utf8.push(0xff);
        utf8.extend_from_slice(&0u64.to_le_bytes());
        assert!(decode(&sealed(utf8)).is_err());
    }

    #[test]
    fn block_enforces_the_module_rule() {
        let f = files(&[("a.tai", "print(1)\n"), ("main.tai", "import a\n")]);
        let e = block(&f).unwrap_err();
        assert_eq!(e, "a.tai:1: modules accept definitions and imports only");
        let f = files(&[("main.tai", "print(\n")]);
        assert!(block(&f).unwrap_err().starts_with("main.tai: "));
    }

    struct Dir(std::path::PathBuf);
    impl Dir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("tai-embed-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn write(&self, name: &str, src: &str) -> std::path::PathBuf {
            let p = self.0.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, src).unwrap();
            p
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn block_of_sources_equals_modules_load() {
        let d = Dir::new("modules");
        d.write("shapes.tai", "import util\nstruct Box {\n    w: Int\n}\nfn area(b: Box) -> Int {\n    return twice(b.w)\n}\n");
        d.write("util.tai", "fn twice(x) = x * 2\n");
        d.write("คำ.tai", "import util\nfn ทักทาย() = \"สวัสดี\"\n");
        let main = d.write(
            "app.tai",
            "import shapes\nimport util\nimport คำ\nb = Box(4)\nprint(area(b))\nprint(ทักทาย())\n",
        );
        let main = main.to_str().unwrap();
        let src = modules::sources(main).unwrap();
        let names: Vec<&str> = src.0.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["util.tai", "shapes.tai", "คำ.tai", "app.tai"]);
        assert_eq!(src.0[0].1, "fn twice(x) = x * 2\n");
        let embedded =
            block(&decode(&encode(&with_rules(Options::default(), None, src))).unwrap()).unwrap();
        assert_eq!(
            format!("{embedded:?}"),
            format!("{:?}", modules::load(main).unwrap())
        );
    }

    #[test]
    fn display_names_are_relative_to_the_main_file() {
        let d = Dir::new("names");
        d.write("app/lib.tai", "fn one() = 1\n");
        let main = d.write("app/main.tai", "import lib\nprint(one())\n");
        let src = modules::sources(main.to_str().unwrap()).unwrap();
        for (name, _) in &src.0 {
            assert!(!name.contains(d.0.to_str().unwrap()), "{name}");
        }
        assert_eq!(src.0.last().unwrap().0, "main.tai");
    }

    #[test]
    fn sources_refuse_a_new_import_after_statements() {
        let d = Dir::new("order");
        d.write("a.tai", "fn f() = 1\n");
        d.write("b.tai", "import a\nfn g() = f()\n");
        let late = d.write("late.tai", "x = 1\nimport a\nprint(f())\n");
        let e = modules::sources(late.to_str().unwrap()).unwrap_err();
        assert!(
            e.ends_with(
                "late.tai:2: move 'import a' above the other statements to build this program"
            ),
            "{e}"
        );
        // `tai run` keeps accepting it; only building needs the order.
        assert!(modules::load(late.to_str().unwrap()).is_ok());
        // The same rule holds inside a module: a definition, then an import that adds a module.
        d.write("mid.tai", "fn h() = 2\nimport a\n");
        let via = d.write("via.tai", "import mid\nprint(h())\n");
        let e = modules::sources(via.to_str().unwrap()).unwrap_err();
        assert!(
            e.ends_with(
                "mid.tai:2: move 'import a' above the other statements to build this program"
            ),
            "{e}"
        );
        // Re-importing a module that is already loaded adds nothing, so it may come later.
        let again = d.write("again.tai", "import b\nx = g()\nimport a\nprint(x)\n");
        let again = again.to_str().unwrap();
        let src = modules::sources(again).unwrap();
        assert_eq!(
            format!(
                "{:?}",
                block(&with_rules(Options::default(), None, src)).unwrap()
            ),
            format!("{:?}", modules::load(again).unwrap())
        );
    }

    // Runs inside an injected copy of this test binary (see below);
    // in the ordinary test run it proves that no section means `None`.
    #[test]
    fn self_section_probe() {
        let Ok(expected) = std::env::var("TAI_EMBED_PROBE") else {
            assert!(load_self().is_none());
            return;
        };
        let got = load_self().expect("taiapp section").expect("valid payload");
        assert_eq!(got, files(&[("main.tai", &expected)]));
    }

    #[test]
    fn load_self_reads_what_libsui_injects() {
        let d = Dir::new("inject");
        let exe = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let text = "print(\"สวัสดี\")\n";
        let out = d.0.join(if cfg!(windows) { "probe.exe" } else { "probe" });
        std::fs::write(
            &out,
            inject(exe, encode(&files(&[("main.tai", text)]))).unwrap(),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        #[cfg(target_os = "macos")]
        {
            let v = std::process::Command::new("codesign")
                .args(["--verify", "--strict"])
                .arg(&out)
                .output()
                .unwrap();
            assert!(v.status.success(), "{}", String::from_utf8_lossy(&v.stderr));
        }
        let run = std::process::Command::new(&out)
            .args([
                "--exact",
                "embed::tests::self_section_probe",
                "--test-threads=1",
            ])
            .env("TAI_EMBED_PROBE", text)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&run.stdout);
        assert!(
            run.status.success() && stdout.contains("1 passed"),
            "{stdout}{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
}
