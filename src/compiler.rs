use super::*;
use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    process::{Command, Stdio},
};

/// The parts of the runtime that a generated program needs.
#[derive(Default)]
pub struct Needs {
    pub full: Cell<bool>,
    pub frame: Cell<bool>,
    pub stats: Cell<bool>,
    pub text: Cell<bool>,
    pub lists: Cell<bool>,
    pub files: Cell<bool>,
    pub bits: Cell<bool>,
    pub chart: Cell<bool>,
    pub secret: Cell<bool>,
    pub process: Cell<bool>,
    pub sqlite: Cell<bool>,
    pub html: Cell<bool>,
    pub ui: Cell<bool>,
    pub web: Cell<bool>,
    pub data: Cell<bool>,
    pub args: Cell<bool>,
    /// Tables or AI, with much more code than all the rest.
    pub large: Cell<bool>,
}
impl Needs {
    /// Code for a call of a built-in function, which gives an `R<Value>`. `args` is code for
    /// a slice of all `count` arguments, and `model` whether the first one is a model.
    pub fn outside(&self, n: &str, count: usize, model: Option<bool>, args: &str) -> String {
        if n == "print" {
            return format!("print({args})");
        }
        self.full.set(true);
        if text::signature(n).is_some() {
            self.text.set(true);
            return match text::direct(n) {
                Some(_) => format!("text::{n}({args})"),
                None => format!("text::call({n:?},{args})"),
            };
        }
        if lists::direct(n).is_some() {
            self.lists.set(true);
            return format!("lists::{n}({args})");
        }
        if bits::direct(n).is_some() {
            self.bits.set(true);
            return format!("bits::{n}({args})");
        }
        if chart::direct(n).is_some() {
            self.chart.set(true);
            return format!("chart::{n}({args})");
        }
        if secret::direct(n).is_some() {
            self.secret.set(true);
            return format!("secret::{n}({args})");
        }
        if files::signature(n).is_some() {
            self.bits.set(true);
            self.files.set(true);
            return format!("files::call({n:?},{args})");
        }
        if process::signature(n).is_some() {
            self.process.set(true);
            return format!("process::call({n:?},{args})");
        }
        let predict = n == "predict";
        if nn::signature(n, count).is_some() || predict && model == Some(true) {
            self.large.set(true);
            return format!("nn::call({n:?},{args},vm)");
        }
        if predict && model.is_none() {
            self.large.set(true);
            self.stats.set(true);
            // What the slice holds stays until the end of the `match`.
            return format!(
                "match {args}{{all=>if matches!(all[0],Value::Model(_)){{nn::call({n:?},all,vm)}}\
                 else{{stats::call({n:?},all)}}}}"
            );
        }
        if sqlite::signature(n).is_some() {
            self.sqlite.set(true);
            return format!("sqlite::call({n:?},{args})");
        }
        if html::known(n) {
            self.html.set(true);
            return format!("html::call({n:?},{args})");
        }
        if frame::signature(n).is_some() {
            self.large.set(true);
            self.frame.set(true);
            self.data.set(true);
            return format!("frame::call({n:?},{args},vm.workers)");
        }
        if stats::signature(n).is_some() {
            self.stats.set(true);
            return format!("stats::call({n:?},{args})");
        }
        if data::signature(n).is_some() {
            self.data.set(true);
            if n == "args" {
                self.args.set(true)
            }
            return match data::direct(n) {
                Some(_) => format!("data::{n}({args})"),
                None => format!("data::call({n:?},{args},&vm.args)"),
            };
        }
        match n {
            "put" | "push" | "set_at" | SET_ITEM => format!("changed({n:?},{args})"),
            "len" => format!("length({args})"),
            parser::PAIRS => format!("pairs({args})"),
            parser::PAIR_KEY => format!("pair_key({args})"),
            parser::PAIR_VALUE => format!("pair_value({args})"),
            "has" => format!("has({args})"),
            n => {
                self.large.set(true);
                let known = math::BUILTINS.contains(&n) || math::TRAINING.contains(&n);
                let f = if known { "builtin" } else { "standard" };
                format!("vm.{f}({n:?},{args})")
            }
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Runtime {
    Scalar,
    Full,
    Ui,
}
// SQLite and window runtimes link macOS system libraries in this version.
fn native_support(sqlite: bool, ui: bool, macos: bool) -> R<()> {
    if (sqlite || ui) && !macos {
        return Err(
            "native build of SQLite or window programs requires macOS in this version".into(),
        );
    }
    Ok(())
}
/// A file of `src`, for a native program.
macro_rules! source_of {
    ($name:literal) => {
        packed::text(packed!(concat!("src/", $name)))
    };
}
/// ui.rs with its page assets inlined: generated programs are compiled from stdin, where
/// `include_str!` has no directory to resolve "ui/..." against.
fn ui_source() -> String {
    let mut code = source_of!("ui.rs");
    for (name, asset) in [
        ("ui/page.html", source_of!("ui/page.html")),
        ("ui/app.js", source_of!("ui/app.js")),
        ("ui/app.css", source_of!("ui/app.css")),
    ] {
        code = code.replace(&format!("include_str!({name:?})"), &format!("{asset:?}"));
    }
    code
}
/// A program for rustc.
struct Native {
    code: String,
    runtime: Runtime,
    /// See `Needs`.
    large: bool,
    release: bool,
}
fn source(block: &Block, release: bool, rules: Option<allow::Rules>) -> R<Native> {
    check::notes(block, rules.is_some())?;
    let (mut functions, mut structs) = (ir::Functions::new(), code::Structs::new());
    for (_, s) in block {
        match s {
            Stmt::Def(n, f) => {
                functions.insert(n.clone(), Rc::new(f.clone()));
            }
            Stmt::Struct(n, fields) => {
                structs.insert(n.clone(), Rc::new(Schema::new(n, fields)));
            }
            _ => {}
        }
    }
    let case = |s: &Stmt| matches!(s, Stmt::Struct(n, _) if parser::case_of(n).is_some());
    if block.iter().any(|(_, s)| case(s)) {
        return Err("--native cannot use enum yet, build it without --native".into());
    }
    // What reads them is a crate, and native programs have none.
    let pictures = |n: &str| pictures::direct(n).is_some() && !functions.contains_key(n);
    if calls_where(block, &mut { pictures }) {
        return Err("--native cannot use pictures yet, build it without --native".into());
    }
    let needs = Needs::default();
    let program = rust::write(block, &functions, &structs, &needs).ok_or_else(|| {
        match has(block, &mut |e| matches!(e, Expr::Fn(..) | Expr::Apply(..))) {
            true => "--native cannot use functions as values yet, build it without --native",
            false => "cannot make native code of this program, build it without --native",
        }
    })?;
    native_support(
        needs.sqlite.get(),
        needs.ui.get(),
        cfg!(target_os = "macos"),
    )?;
    let full = needs.full.get();
    let runtime = if needs.ui.get() {
        Runtime::Ui
    } else if full {
        Runtime::Full
    } else {
        Runtime::Scalar
    };
    let mut code = String::from(
        r#"#![allow(dead_code,unused,unreachable_code)]
use std::rc::Rc;
#[derive(Default)]
struct Vm{workers:usize,args:Vec<String>,rng:u64,start:Option<std::time::Instant>,end:stack::End,c:&'static [Str],k:&'static [Rc<str>]}
#[global_allocator] static MEMORY:pool::Pool=pool::Pool;
"#,
    );
    code += &source_of!("output.rs");
    code += &source_of!("letters.rs");
    let mut types = source_of!("typed_runtime.rs");
    if full {
        code += &source_of!("values.rs");
        code += &source_of!("fields.rs");
        code += &source_of!("structs.rs");
        types += &source_of!("typed_values.rs")
    } else {
        code += &source_of!("scalar_runtime.rs")
    }
    let page = if needs.ui.get() {
        ui_source()
    } else {
        String::new()
    };
    let tables = needs.frame.get();
    let sqlite = needs.sqlite.get();
    for (name, used, text) in [
        ("allow", full, source_of!("allow.rs")),
        ("pool", true, source_of!("pool.rs")),
        ("t", true, types),
        ("stack", true, source_of!("stack.rs")),
        ("small", true, source_of!("small.rs")),
        ("frame", tables, source_of!("frame.rs")),
        ("formula", tables, source_of!("formula.rs")),
        ("cells", tables, source_of!("cells.rs")),
        ("groups", tables, source_of!("groups.rs")),
        ("columns", tables, source_of!("columns.rs")),
        ("stats", needs.stats.get(), source_of!("stats.rs")),
        ("text", needs.text.get(), source_of!("text.rs")),
        ("lists", needs.lists.get(), source_of!("lists.rs")),
        ("thai", needs.lists.get() || tables, source_of!("thai.rs")),
        ("bits", needs.bits.get(), source_of!("bits.rs")),
        ("files", needs.files.get(), source_of!("files.rs")),
        ("process", needs.process.get(), source_of!("process.rs")),
        ("math", full, source_of!("math.rs")),
        ("metal", full, source_of!("metal.rs")),
        ("curves", full, source_of!("curves.rs")),
        ("nn", full, source_of!("nn.rs")),
        ("onnx", full, source_of!("onnx.rs")),
        ("layers", full, source_of!("layers.rs")),
        ("tensor", full, source_of!("tensor.rs")),
        ("autograd", full, source_of!("autograd.rs")),
        ("parallel", full, source_of!("parallel.rs")),
        ("bytes", full, source_of!("bytes.rs")),
        ("sqlite", sqlite, source_of!("sqlite.rs")),
        (
            "chart",
            needs.chart.get() || needs.html.get() || needs.ui.get(),
            source_of!("chart.rs"),
        ),
        ("secret", needs.secret.get(), source_of!("secret.rs")),
        ("html", needs.html.get(), source_of!("html.rs")),
        ("ui", needs.ui.get(), page),
        ("web", needs.web.get(), source_of!("web.rs")),
        ("data", needs.data.get(), source_of!("data.rs")),
    ] {
        let text = match (used, name) {
            (true, _) => text.as_str(),
            // Values may hold one.
            (_, "sqlite") => "pub struct Database;",
            (_, "secret") => "#[derive(PartialEq)] pub struct Hidden;",
            _ => "",
        };
        code += &format!("mod {name}{{\n{text}\n}}\n")
    }
    code += &program;
    let args = if needs.args.get() {
        "std::env::args().skip(1).collect()"
    } else {
        "vec![]"
    };
    // Without the full runtime there is nothing to limit. The names begin where it starts.
    let limits = match rules {
        Some(rules) if full => {
            let list = |all: &[String]| {
                let all: Vec<_> = all.iter().map(|x| format!("{x:?}.into()")).collect();
                format!("vec![{}]", all.join(","))
            };
            format!(
                "allow::limit(allow::Rules{{read:{},write:{},run:{},app_data:{},serve:{},secrets:{}}},\
                 std::path::Path::new(\"\"))",
                list(&rules.read),
                list(&rules.write),
                list(&rules.run),
                list(&rules.app_data),
                rules.serve,
                list(&rules.secrets)
            )
        }
        _ => "Ok::<(),String>(())".into(),
    };
    code += &format!(
        "fn main(){{stack::run(start)}}fn start(){{pool::own();let done={limits}.and_then(|()|run(&mut Vm{{args:{args},..Vm::default()}},0));\
         if let Err(e)=done.and(printed().map_err(|e|e.to_string())){{\
         eprintln!(\"error: {{e}}\");std::process::exit(1)}}}}\n"
    );
    Ok(Native {
        code,
        runtime,
        large: needs.large.get(),
        release,
    })
}
/// Reads a program and checks all of it, so a mistake shows before any line has run.
pub fn load(file: &str) -> R<Block> {
    load_with_notes(file, false)
}
fn load_with_notes(file: &str, checking: bool) -> R<Block> {
    use std::io::IsTerminal as _;
    let program = modules::open(file).map_err(|e| editor::explain(file, e))?;
    let notes = program.notes(project::limits(file.as_ref())?.is_some());
    let notes = notes.map_err(|e| format!("{file}: {}", editor::explain(file, e)))?;
    let block = program.block;
    front::close();
    if checking {
        modules::separated(file, &block, true)?;
    }
    // Another program that reads what this one prints should see no more than that.
    if !notes.is_empty() && (checking || std::io::stderr().is_terminal()) {
        for note in notes {
            eprintln!("note: {file}: {note}")
        }
    }
    Ok(block)
}
pub fn command(args: &[String], project_build: bool) -> R<()> {
    let file = args.get(1).ok_or("expected FILE.tai")?;
    if args[0] == "check" {
        if args.len() != 2 {
            return Err("usage: tai check FILE.tai".into());
        }
        load_with_notes(file, true)?;
        println!("checked {file}");
        return Ok(());
    }
    if !cfg!(target_os = "macos") && args[2..].iter().any(|a| a == "--app") {
        return Err("--app requires macOS".into());
    }
    let mut native = false;
    let mut app = false;
    let mut release = false;
    let mut options = embed::Options::default();
    let mut dst = PathBuf::from(file).with_extension("");
    let mut iter = args[2..].iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--native" => native = true,
            // Embed mode reuses this runtime as built, so --release only affects --native.
            "--release" => release = true,
            "--app" => app = true,
            "--sandbox" => options.sandbox = true,
            // Programs from Rust make no code while they run in any case.
            "--no-jit" => options.no_jit = true,
            "-o" => dst = iter.next().ok_or("missing output path")?.into(),
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    if native && options.sandbox {
        return Err(
            "--sandbox and --native do not work together, build it without --native".into(),
        );
    }
    if native && !has_rust() {
        eprintln!("note: no rustc here, so the program makes its machine code while it runs");
        native = false
    }
    let job = if native {
        let block = modules::load(file).map_err(|e| editor::explain(file, e))?;
        if separate::needed(&block) {
            return Err("separate packages need Tai, build it without --native".into());
        }
        let native = source(
            &block,
            release,
            project::limits(file.as_ref())?.map(|(rules, _)| rules),
        )
        .map_err(|e| format!("{file}: {}", editor::explain(file, e)))?;
        Job::Native(native)
    } else {
        let files = modules::sources(file).map_err(|e| editor::explain(file, e))?;
        // The runtime would only meet these errors when the program runs.
        let explained = |e| format!("{file}: {}", editor::explain(file, e));
        let rules = project::rules_text(file.as_ref())?;
        let files = embed::with_rules(options, rules.clone(), files);
        let block = embed::block(&files).map_err(explained)?;
        if options.sandbox {
            let rules = rules.as_deref().map(project::rules_from).transpose()?;
            sandbox::possible(&rules.unwrap_or_default(), &block)?
        }
        check::notes(&block, rules.is_some()).map_err(explained)?;
        let mut separate = modules::separated(file, &block, false)?;
        if options.no_jit {
            separate.iter_mut().for_each(embed::without_jit)
        }
        let files = [separate::written(&separate), files].concat();
        Job::Embed {
            runtime: runtime()?,
            payload: embed::encode(&files),
            window: uses_window(&block),
        }
    };
    if app {
        if !job.window() {
            return Err("--app requires a Tai window".into());
        }
        if dst.extension().is_none_or(|x| x != "app") {
            dst.as_mut_os_string().push(".app")
        }
    } else {
        dst = executable_name(dst, cfg!(windows));
    }
    let cache = if project_build && !app {
        Some(Cache::new(&dst, job.key()?)?)
    } else {
        None
    };
    if cache.as_ref().is_some_and(|c| c.hit) {
        println!("fresh {}", dst.display());
        return Ok(());
    }
    if cache.is_none() && (dst.exists() || dst.is_symlink()) {
        return Err(format!(
            "{} already exists, delete it first or choose a new -o path",
            dst.display()
        ));
    }
    let parent = dst.parent().ok_or("invalid output path")?;
    let tmp = parent.join(format!(".tai-build-{}", std::process::id()));
    fs::create_dir(&tmp).map_err(|e| format!("{}: {}", parent.display(), reason(&e)))?;
    let result = job.produce(&tmp).and_then(|binary| {
        if app {
            bundle(&binary, &tmp, &dst)
        } else if let Some(c) = &cache {
            c.publish(&binary, &dst)
        } else {
            fs::hard_link(&binary, &dst).map_err(|e| e.to_string())
        }
    });
    let _ = fs::remove_dir_all(&tmp);
    result?;
    println!("built {}", dst.display());
    Ok(())
}
// Windows only starts programs with an extension, so a bare output name gets `.exe`.
fn executable_name(mut dst: PathBuf, windows: bool) -> PathBuf {
    if windows && dst.extension().is_none() {
        dst.set_extension("exe");
    }
    dst
}
/// Whether there is a `rustc` to call. Whether it works shows when it is called.
fn has_rust() -> bool {
    let name = format!("rustc{}", std::env::consts::EXE_SUFFIX);
    std::env::var_os("PATH")
        .is_some_and(|all| std::env::split_paths(&all).any(|dir| dir.join(&name).is_file()))
}
/// Whether the program calls one of these built-in names.
pub fn calls(block: &Block, names: &[&str]) -> bool {
    names.iter().any(|n| parser::may_have(n)) && calls_where(block, &mut |n| names.contains(&n))
}
/// Visits the name of every call until `hit` accepts one. A name of a function is as good as a
/// call, which may come later.
pub fn calls_where(block: &Block, hit: &mut dyn FnMut(&str) -> bool) -> bool {
    has(block, &mut |e| match e {
        Expr::Call(n, _) | Expr::Fn(n, _) => hit(n),
        Expr::Apply(_, n, _) => !n.is_empty() && hit(n),
        _ => false,
    })
}
/// The names of all variables in a piece of a program.
pub fn variables(block: &[(usize, Stmt)], found: &mut dyn FnMut(&str)) {
    has(block, &mut |e| {
        if let Expr::Name(n) | Expr::Apply(_, n, _) = e {
            found(&n.name)
        }
        false
    });
}
/// Visits everything that gives a value until `hit` accepts one.
fn has(block: &[(usize, Stmt)], hit: &mut dyn FnMut(&Expr) -> bool) -> bool {
    fn expr(e: &Expr, hit: &mut dyn FnMut(&Expr) -> bool) -> bool {
        use Expr::*;
        hit(e)
            || match e {
                Call(_, all) | Fn(_, all) | Array(all) => all.iter().any(|e| expr(e, hit)),
                Apply(f, _, args) => expr(f, hit) || args.iter().any(|e| expr(e, hit)),
                Dict(items) => items.iter().any(|(_, e)| expr(e, hit)),
                Field(a, _) | Not(a) | Named(_, a) => expr(a, hit),
                Index(a, b) | Binary(_, a, b) => expr(a, hit) || expr(b, hit),
                Lit(_) | Name(_) => false,
            }
    }
    block.iter().any(|(_, s)| match s {
        Stmt::Import(_) | Stmt::Struct(..) | Stmt::Break | Stmt::Continue => false,
        Stmt::Def(_, f) => has(&f.2, hit),
        Stmt::Bind(.., e) | Stmt::Set(_, e) | Stmt::Return(e) | Stmt::Eval(e) => expr(e, hit),
        Stmt::If(e, a, b) => expr(e, hit) || has(a, hit) || has(b, hit),
        Stmt::While(_, e, b) | Stmt::Each(_, _, e, b) => expr(e, hit) || has(b, hit),
        Stmt::For(_, _, a, b, body) => expr(a, hit) || expr(b, hit) || has(body, hit),
    })
}
fn uses_window(block: &Block) -> bool {
    calls(block, &["window", "window_test"])
}
enum Job {
    Native(Native),
    Embed {
        // Read once, so the cache key and the output come from the same runtime.
        runtime: Vec<u8>,
        payload: Vec<u8>,
        window: bool,
    },
}
impl Job {
    fn window(&self) -> bool {
        match self {
            Job::Native(native) => native.runtime == Runtime::Ui,
            Job::Embed { window, .. } => *window,
        }
    }
    // What decides the output: the mode, its toolchain or runtime, and the program.
    fn key(&self) -> R<String> {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(env!("CARGO_PKG_VERSION"));
        match self {
            Job::Native(native) => {
                hash.update("native");
                hash.update([native.release as u8]);
                hash.update(compiler_identity()?);
                hash.update(native.code.as_bytes());
                #[cfg(target_os = "macos")]
                if native.runtime != Runtime::Scalar {
                    hash.update(METAL_OBJECT);
                }
                #[cfg(target_os = "macos")]
                if native.runtime == Runtime::Ui {
                    hash.update(UI_OBJECT);
                }
            }
            Job::Embed {
                runtime, payload, ..
            } => {
                hash.update("embed");
                hash.update(sign::pages(runtime));
                hash.update(payload);
            }
        }
        Ok(format!("{:x}", hash.finalize()))
    }
    // Writes the finished executable inside the private staging directory.
    fn produce(self, tmp: &std::path::Path) -> R<PathBuf> {
        let binary = tmp.join("program");
        match self {
            Job::Native(native) => native.compile(&binary, tmp)?,
            Job::Embed {
                runtime, payload, ..
            } => {
                let built = embed::inject(runtime, payload)?;
                let mut options = fs::OpenOptions::new();
                options.write(true).create_new(true);
                // Executable for everyone the umask allows, like a linker's output.
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o777);
                options
                    .open(&binary)
                    .and_then(|mut f| f.write_all(&built))
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(binary)
    }
}
// The running `tai` is the runtime every embedded program is built from.
fn runtime() -> R<Vec<u8>> {
    std::env::current_exe()
        .and_then(fs::read)
        .map_err(|e| format!("cannot read the tai runtime: {e}"))
}
impl Native {
    /// How rustc makes the program faster. It works on several parts of one at a time.
    fn speed(&self) -> &'static [&'static str] {
        match (self.release, self.large) {
            // The parts stay apart, which saves much time and costs little speed.
            (false, _) => &["-Copt-level=2", "-Ccodegen-units=16", "-Clto=off"],
            (true, false) => &["-Copt-level=3", "-Ccodegen-units=1"],
            // Takes half the time of a single part. What needs time in such a program is in
            // the runtime, and that gets no slower.
            (true, true) => &["-Copt-level=3", "-Ccodegen-units=8"],
        }
    }
    fn compile(&self, binary: &std::path::Path, _tmp: &std::path::Path) -> R<()> {
        let mut command = Command::new("rustc");
        #[cfg(target_os = "macos")]
        if self.runtime != Runtime::Scalar {
            if self.runtime == Runtime::Ui {
                let object = _tmp.join("tai-ui.o");
                fs::write(&object, UI_OBJECT).map_err(|e| e.to_string())?;
                command
                    .arg("-C")
                    .arg(format!("link-arg={}", object.display()));
            }
            let object = _tmp.join("tai-metal.o");
            fs::write(&object, METAL_OBJECT).map_err(|e| e.to_string())?;
            command
                .arg("-lobjc")
                .arg("-C")
                .arg(format!("link-arg={}", object.display()));
        }
        // As much for nested calls as `tai` itself has, see `stack.rs`.
        #[cfg(any(windows, target_os = "macos"))]
        command.arg(if cfg!(target_os = "macos") {
            "-Clink-arg=-Wl,-stack_size,0x20000000"
        } else if cfg!(target_env = "msvc") {
            "-Clink-arg=/STACK:536870912"
        } else {
            "-Clink-arg=-Wl,--stack,536870912"
        });
        // The tests of Tai also check what the runtime takes for granted.
        if cfg!(debug_assertions) && !self.release {
            command.arg("-Cdebug-assertions=on");
        }
        let mut child = command
            .args([
                "--edition=2024",
                "--crate-name=tai_app",
                "-Cpanic=abort",
                "-Cstrip=symbols",
            ])
            .args(self.speed())
            .args(["-", "-o"])
            .arg(binary)
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("rustc required for native build: {e}"))?;
        let written = child.stdin.take().unwrap().write_all(self.code.as_bytes());
        let status = child.wait().map_err(|e| e.to_string())?;
        written.map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("native build failed".into());
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
const UI_OBJECT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tai-ui.o"));
#[cfg(target_os = "macos")]
const METAL_OBJECT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tai-metal.o"));
struct Cache {
    stamp: PathBuf,
    key: String,
    previous: Option<String>,
    hit: bool,
}
fn digest_file(file: &std::path::Path) -> R<String> {
    use sha2::{Digest, Sha256};
    let mut f = fs::File::open(file).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", h.finalize()))
}
// Ask rustup on each invocation so directory and environment overrides still apply.
// Only use file identities for standard macOS rustup layouts. Wrappers need -vV.
#[cfg(target_os = "macos")]
fn rustup_identity() -> Option<Vec<u8>> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let proxy = std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join("rustc"))
        .find(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })?;
    let manager = proxy.canonicalize().ok()?;
    if !proxy.is_symlink() || manager.file_name()? != "rustup" {
        return None;
    }
    let result = Command::new(&manager)
        .args(["which", "rustc"])
        .output()
        .ok()?;
    if !result.status.success() {
        return None;
    }
    let path = PathBuf::from(std::str::from_utf8(&result.stdout).ok()?.trim_end());
    if !path.is_absolute() || !path.ends_with("bin/rustc") || path.is_symlink() {
        return None;
    }
    let lib = path.parent()?.parent()?.join("lib");
    let mut drivers = vec![];
    for entry in fs::read_dir(&lib).ok()? {
        let file = entry.ok()?.path();
        let name = file.file_name()?.to_str()?;
        if name.starts_with("librustc_driver-") && name.ends_with(".dylib") {
            drivers.push(file);
        }
    }
    if drivers.len() != 1 {
        return None;
    }
    let mut id = b"rustup-mac-v1".to_vec();
    for file in [manager, path, drivers.pop()?, lib.join("libLLVM.dylib")] {
        let m = file.metadata().ok()?;
        if !m.is_file() {
            return None;
        }
        id.extend_from_slice(file.as_os_str().as_encoded_bytes());
        id.push(0);
        for n in [
            m.dev(),
            m.ino(),
            m.len(),
            m.ctime() as u64,
            m.ctime_nsec() as u64,
            m.mtime() as u64,
            m.mtime_nsec() as u64,
        ] {
            id.extend_from_slice(&n.to_le_bytes());
        }
    }
    Some(id)
}
fn compiler_identity() -> R<Vec<u8>> {
    #[cfg(target_os = "macos")]
    if let Some(id) = rustup_identity() {
        return Ok(id);
    }
    let info = Command::new("rustc")
        .arg("-vV")
        .output()
        .map_err(|e| format!("rustc required: {e}"))?;
    if !info.status.success() {
        return Err("cannot determine rustc version".into());
    }
    Ok(info.stdout)
}
impl Cache {
    fn new(dst: &std::path::Path, key: String) -> R<Self> {
        let stamp = dst.with_extension("tai-cache");
        if dst.is_symlink() || stamp.is_symlink() {
            return Err("build output cannot be a symlink".into());
        }
        let old = if stamp.exists() {
            fs::read_to_string(&stamp).map_err(|e| e.to_string())?
        } else {
            String::new()
        };
        if stamp.exists() && !old.starts_with("tai-build-v1 ") {
            return Err(format!("unrecognized cache file {}", stamp.display()));
        }
        let previous = if dst.exists() {
            Some(digest_file(dst)?)
        } else {
            None
        };
        let mut hit = false;
        if let Some(id) = &previous {
            if old.split_whitespace().nth(2) != Some(id) {
                return Err(format!(
                    "{} is not an unchanged Tai build, choose -o PATH",
                    dst.display()
                ));
            }
            hit = old == format!("tai-build-v1 {key} {id}\n");
        }
        Ok(Self {
            stamp,
            key,
            previous,
            hit,
        })
    }
    fn publish(&self, binary: &std::path::Path, dst: &std::path::Path) -> R<()> {
        let id = digest_file(binary)?;
        if let Some(old) = &self.previous {
            if dst.is_symlink() || digest_file(dst)? != *old {
                return Err("output changed during build".into());
            }
            fs::rename(binary, dst).map_err(|e| e.to_string())?;
        } else {
            fs::hard_link(binary, dst).map_err(|e| e.to_string())?
        }
        project::replace(&self.stamp, &format!("tai-build-v1 {} {id}\n", self.key))
    }
}

// Build in a private staging directory. Publish only a complete signed bundle,
// without overwriting another application or a pre-existing symlink.
fn bundle(binary: &std::path::Path, tmp: &std::path::Path, dst: &std::path::Path) -> R<()> {
    use sha2::{Digest, Sha256};
    let name = dst
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("invalid app name")?;
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err("invalid app name".into());
    }
    let id = format!("local.tai.app-{:x}", Sha256::digest(name.as_bytes()));
    let escaped = name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let compiler_version = env!("CARGO_PKG_VERSION");
    let info = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>TaiApp</string>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleName</key><string>{escaped}</string>
<key>CFBundleDisplayName</key><string>{escaped}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>{compiler_version}</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>"#
    );
    let stage = tmp.join("TaiApp.app");
    let contents = stage.join("Contents");
    let mac = contents.join("MacOS");
    fs::create_dir_all(&mac).map_err(|e| e.to_string())?;
    fs::write(contents.join("Info.plist"), info).map_err(|e| e.to_string())?;
    fs::rename(binary, mac.join("TaiApp")).map_err(|e| e.to_string())?;
    let output = Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(&stage)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    fs::create_dir(dst).map_err(|e| e.to_string())?;
    if let Err(e) = fs::rename(contents, dst.join("Contents")) {
        let _ = fs::remove_dir(dst);
        return Err(e.to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{executable_name, native_support, ui_source};
    use std::path::PathBuf;
    #[test]
    fn windows_outputs_get_exe() {
        let name = |p: &str, windows| executable_name(PathBuf::from(p), windows);
        assert_eq!(name("dir/app", true), PathBuf::from("dir/app.exe"));
        assert_eq!(name("dir/app.exe", true), PathBuf::from("dir/app.exe"));
        assert_eq!(name("dir/app.bin", true), PathBuf::from("dir/app.bin"));
        assert_eq!(name("dir/app", false), PathBuf::from("dir/app"));
        assert_eq!(
            name("build/debug/ไทย", true),
            PathBuf::from("build/debug/ไทย.exe")
        );
    }
    #[test]
    fn ui_source_inlines_every_asset() {
        let code = ui_source();
        assert!(!code.contains("include_str!(\""), "an asset is not inlined");
        assert!(code.contains("X-Tai-Token"));
    }
    #[test]
    fn native_support_needs_macos_for_sqlite_and_windows() {
        assert!(native_support(false, false, false).is_ok());
        assert!(native_support(true, false, true).is_ok());
        assert!(native_support(false, true, true).is_ok());
        for (sqlite, ui) in [(true, false), (false, true), (true, true)] {
            assert_eq!(
                native_support(sqlite, ui, false).unwrap_err(),
                "native build of SQLite or window programs requires macOS in this version"
            );
        }
    }
}
