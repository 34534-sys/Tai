// Modules with names of their own: the same result from run, build and build --native.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let dir = std::env::temp_dir().join(format!("tai-modules-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for (file, text) in files {
            let path = dir.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap()
        }
        Self(dir)
    }
    fn tai(&self, args: &[&str]) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        c.current_dir(&self.0).args(args).output().unwrap()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn text(x: &[u8]) -> String {
    String::from_utf8_lossy(x).replace("\r\n", "\n")
}
fn good(name: &str, files: &[(&str, &str)], wanted: &str) {
    agree(
        name,
        files,
        wanted,
        &[("build", None), ("native", Some("--native"))],
    )
}
/// The same without --native, which cannot do all of it yet.
fn embedded(name: &str, files: &[(&str, &str)], wanted: &str) {
    agree(name, files, wanted, &[("build", None)])
}
fn agree(name: &str, files: &[(&str, &str)], wanted: &str, ways: &[(&str, Option<&str>)]) {
    let d = Dir::new(name, files);
    let same = |what: &str, o: Output| {
        assert_eq!(
            text(&o.stdout),
            wanted,
            "{name} {what}: {}",
            text(&o.stderr)
        );
        assert!(o.status.success(), "{name} {what}")
    };
    same("run", d.tai(&["run", "main.tai"]));
    for &(what, more) in ways {
        let exe = d.0.join(format!("{what}.exe"));
        let path = exe.to_str().unwrap();
        let args = ["build", "main.tai", "-o", path].into_iter().chain(more);
        let o = d.tai(&args.collect::<Vec<_>>());
        assert!(o.status.success(), "{name} {what}: {}", text(&o.stderr));
        // Elsewhere, so that it needs none of the files.
        let mut c = Command::new(&exe);
        same(what, c.current_dir(Path::new("/")).output().unwrap())
    }
}
fn bad(name: &str, files: &[(&str, &str)], wanted: &str) {
    let d = Dir::new(name, files);
    for cmd in ["check", "run"] {
        let o = d.tai(&[cmd, "main.tai"]);
        assert!(!o.status.success(), "{name}");
        let err = text(&o.stderr);
        assert!(err.contains(wanted), "{name} {cmd}: {err}\nwanted {wanted}")
    }
}
const SQUARE: (&str, &str) = (
    "square.tai",
    "struct Size { side: Int }\nfn area(s) = s * s\nfn twice(s) = area(s) * 2\nfn made(n) -> Size = Size(n)\nfn name() = \"square\"\n",
);
const CIRCLE: (&str, &str) = (
    "circle.tai",
    "struct Size { r: Int }\nfn area(r) = 3 * r * r\nfn twice(r) = area(r) * 2\nfn made(n: Int) -> Size { return Size(n) }\n",
);

#[test]
fn two_modules_with_the_same_names() {
    let main = "import square\nimport circle\n\
        print(square.area(2), circle.area(2), square.twice(3), circle.twice(3))\n\
        a: square.Size = square.Size(4)\n\
        fn side(s: square.Size, more = 1) -> Int { return s.side + more }\n\
        print(a.side, circle.made(5).r, side(square.made(7)), side(more = 2, s = a))\n\
        print(name(), square.name(), square.area(s = 3), 4 |> square.area())\n\
        print(f\"{circle.area(1)}\")\n";
    good(
        "same",
        &[SQUARE, CIRCLE, ("main.tai", main)],
        "4 12 18 54\n4 5 8 6\nsquare square 9 16\n3\n",
    );
}
#[test]
fn the_file_itself_comes_first() {
    // `area` of the program, `area` of each module, and `area` through one import alone.
    let main = "import square\nimport both\nfn area(x) = 100\n\
        print(area(2), square.area(2), square.twice(2), both.all(2))\n";
    let both = (
        "both.tai",
        "import circle\nfn all(x) = area(x) + circle.area(x)\n",
    );
    good(
        "own",
        &[SQUARE, CIRCLE, both, ("main.tai", main)],
        "100 4 8 24\n",
    );
}
#[test]
fn variables_and_built_in_functions_keep_their_meaning() {
    let main = "import square\nimport circle\nstruct P { area: Int }\n\
        fn f(square) = square.area\n\
        print(f(P(5)), round(2.5), square.name())\n";
    let more = |n: &'static str, t: &str| (n, format!("{t}fn round(x) = \"mine\"\n"));
    let (s, c) = (more("square.tai", SQUARE.1), more("circle.tai", CIRCLE.1));
    good(
        "words",
        &[(s.0, &s.1), (c.0, &c.1), ("main.tai", main)],
        "5 3 square\n",
    );
}
#[test]
fn modules_with_the_same_file_name() {
    let main = "import a\nimport b\nprint(a.name(), b.name())\n";
    good(
        "files",
        &[
            (
                "a.tai",
                "import helper\nfn name() = \"a \" + helper.word()\n",
            ),
            ("b.tai", "import other\nfn name() = \"b \" + word()\n"),
            ("helper.tai", "fn word() = \"helper\"\n"),
            ("other.tai", "fn word() = \"other\"\n"),
            ("main.tai", main),
        ],
        "a helper b other\n",
    );
}
#[test]
fn functions_of_modules_as_values() {
    let main = "import square\nimport circle\n\
        print(map([1, 2], square.area), map([1, 2], circle.area))\n\
        print(parallel_map(0, 3, square.area), [square.name][0]())\n";
    let d = Dir::new("values", &[SQUARE, CIRCLE, ("main.tai", main)]);
    let o = d.tai(&["run", "main.tai"]);
    assert_eq!(
        text(&o.stdout),
        "[1, 4] [3, 12]\n[0, 1, 4] square\n",
        "{}",
        text(&o.stderr)
    );
}
#[test]
fn mistakes_name_the_modules() {
    let with = |main: &'static str| [SQUARE, CIRCLE, ("main.tai", main)];
    let both = "import square\nimport circle\n";
    let of = |s: &str| Box::leak(format!("{both}{s}\n").into_boxed_str()) as &'static str;
    for (name, main, wanted) in [
        (
            "several",
            of("print(area(2))"),
            "main.tai: line 3: 'area' is in square and circle, write square.area",
        ),
        (
            "typo",
            of("print(square.aera(2))"),
            "line 3: module 'square' has no 'aera' — did you mean 'square.area'?",
        ),
        (
            "none",
            of("print(square.zzz)"),
            "line 3: module 'square' has no 'zzz'",
        ),
        (
            "type",
            of("fn f(x: Size) = 1"),
            "'Size' is in square and circle, write square.Size",
        ),
        (
            "other_type",
            of("fn f(x: square.Size) = 1\nprint(f(circle.Size(2)))"),
            "expected square.Size, got circle.Size",
        ),
        (
            "count",
            of("print(square.area(1, 2))"),
            "line 3: square.area expects 1 arguments",
        ),
        (
            "not_imported",
            "import square\nprint(circle.area(1))\n",
            "line 2: ",
        ),
    ] {
        bad(name, &with(main), wanted)
    }
    // Inside of a module the error is in its file.
    bad(
        "inside",
        &[
            SQUARE,
            CIRCLE,
            (
                "both.tai",
                "import square\nimport circle\n\nfn f() = area(1)\n",
            ),
            ("main.tai", "import both\nprint(f())\n"),
        ],
        "both.tai: line 4: 'area' is in square and circle",
    );
}

#[test]
fn enums_of_modules() {
    let shapes = "enum Shape { Circle(r: Float64), Empty }\nfn area(s: Shape) -> Float64 { match s { Circle(r) { return r * r } Empty { return 0.0 } } }\n";
    let main = "import shapes
import colors
enum Light { On, Off }
fn size(s: shapes.Shape) {
    match s {
        shapes.Shape.Circle(r) { return r }
        shapes.Shape.Empty { return 0.0 }
    }
}
fn name(c: Color) {
    match c { Red { return \"red\" } Color.Empty { return \"none\" } }
}
c = shapes.Shape.Circle(3.0)
print(c, shapes.area(c), size(Circle(2.0)), name(Red), name(colors.Empty), On)
print(shapes.Empty == Shape.Empty, shapes.Shape.Empty == colors.Shape.Square)
match colors.Shape.Square { colors.Shape.Square { print(\"square\") } }
";
    let colors = "enum Color { Red, Empty }\nenum Shape { Square }\n";
    // Two files have a `Shape`, so its name alone does not say which.
    let files = [
        ("main.tai", main),
        ("shapes.tai", shapes),
        ("colors.tai", colors),
    ];
    let wanted = "'Shape' is in shapes and colors, write shapes.Shape";
    bad("enum-two", &files, wanted);
    let main = main.replace("== Shape.Empty", "== shapes.Shape.Empty");
    let wanted = "Circle(3) 9 2 red Empty On\ntrue false\nsquare\n";
    let wanted = wanted.replace("red Empty", "red none");
    let files = [
        ("main.tai", main.as_str()),
        ("shapes.tai", shapes),
        ("colors.tai", colors),
    ];
    embedded("enum", &files, &wanted);
}
/// A mistake in a module that another module calls: the line of the main file, not of that call.
#[test]
fn a_mistake_two_modules_deep_names_the_line_of_the_main_file() {
    let files = [
        (
            "main.tai",
            "import one\n\n\n\nprint(half(5))\nprint(half(0))\n",
        ),
        (
            "one.tai",
            "import two\nfn half(x) {\n    return inner(x) / 2\n}\n",
        ),
        ("two.tai", "fn inner(x) {\n    return 100 / x\n}\n"),
    ];
    let d = Dir::new("deep", &files);
    let wanted = "main.tai: line 6: two.tai: line 2: ";
    for jit in [None, Some("off"), Some("always")] {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tai"));
        c.current_dir(&d.0).args(["run", "main.tai"]);
        match jit {
            Some(way) => c.env("TAI_JIT", way),
            None => c.env_remove("TAI_JIT"),
        };
        let o = c.output().unwrap();
        assert_eq!(text(&o.stdout), "10\n", "{jit:?}");
        assert!(
            text(&o.stderr).contains(wanted),
            "{jit:?}: {}",
            text(&o.stderr)
        )
    }
}
