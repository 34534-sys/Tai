// What packages may do. A package is somebody else's code, so a project with `[permissions]`
// gives each one its own, and none unless it says so:
//
//     chart = { path = "../chart", permissions = ["read"] }
//
// Which files that are is up to `[permissions]` of the project. A program only calls functions
// by their names, so all this is known before it starts:
//
// - A package uses a built-in function that needs a permission only if it has it.
// - What a package imports has no more permissions than the package. Otherwise it could let
//   the other one do its work.
// - A package only calls what it imports, not the functions of the program or of others.
use super::*;
use std::collections::BTreeSet;

const KINDS: [&str; 6] = ["read", "write", "run", "app_data", "serve", "secrets"];
const ALL: u8 = 0b111111;
fn bit(kind: &str) -> Option<u8> {
    KINDS.iter().position(|x| *x == kind).map(|i| 1 << i)
}
/// The permissions that a built-in function needs.
pub(super) fn needs(n: &str) -> &'static [&'static str] {
    match n {
        "read_text" | "read_async" | "read_csv" | "read_csv_as" | "scan_csv" | "scan_csv_as"
        | "csv_rows" | "load" | "load_onnx" | "read_bytes" | "read_image" | "exists" | "is_dir"
        | "list_dir" | "list_files" => &["read"],
        "write_text" | "write_csv" | "overwrite_csv" | "save" | "overwrite_model" | "make_dir"
        | "overwrite_text" | "write_bytes" | "overwrite_bytes" | "write_image"
        | "overwrite_image" => &["write"],
        "copy_file" | "move_file" | "db_open" => &["read", "write"],
        "run" | "run_live" => &["run"],
        "app_data_dir" => &["app_data"],
        "secret_env" => &["secrets"],
        "serve" | "serve_n" | "window" => &["serve"],
        _ => &[],
    }
}
#[derive(Default)]
pub(super) struct Grants {
    /// Whether anything is limited.
    some: bool,
    /// What a package says about itself.
    own: BTreeMap<PathBuf, u8>,
    /// Who gives how much to whom.
    given: Vec<(PathBuf, PathBuf, u8)>,
    /// The packages with a process of their own.
    apart: BTreeSet<PathBuf>,
}
impl Grants {
    pub(super) fn add(&mut self, path: &Path, m: &Manifest, deps: &Edges, root: bool) -> R<()> {
        self.some |= m.rules.is_some();
        let own = match &m.rules {
            Some(rules) if !root => {
                let has = [
                    !rules.read.is_empty(),
                    !rules.write.is_empty(),
                    !rules.run.is_empty(),
                    !rules.app_data.is_empty(),
                    rules.serve,
                    !rules.secrets.is_empty(),
                ];
                has.iter().rev().fold(0, |all, x| all << 1 | *x as u8)
            }
            _ => ALL,
        };
        self.own.insert(path.into(), own);
        for (name, dir) in deps {
            let item = &m.doc["dependencies"][name];
            let list = item.as_table_like().and_then(|t| t.get("permissions"));
            let given = match list {
                Some(list) => {
                    self.some = true;
                    kinds(list).map_err(|e| format!("{name}: {e}"))?
                }
                None if separate(item).map_err(|e| format!("{name}: {e}"))?
                    || item.as_table_like().is_some_and(|t| t.contains_key("git")) =>
                {
                    self.some = true;
                    0
                }
                None if root && m.rules.is_some() => 0,
                None => ALL,
            };
            if separate(item).map_err(|e| format!("{name}: {e}"))? {
                self.apart.insert(dir.clone());
            }
            self.given.push((path.into(), dir.clone(), given))
        }
        Ok(())
    }
    /// What each package may do in the end.
    fn all(&self) -> BTreeMap<&Path, u8> {
        let mut all: BTreeMap<_, _> = self.own.iter().map(|(p, x)| (p.as_path(), *x)).collect();
        loop {
            let before = all.clone();
            for (from, to, given) in &self.given {
                let most = all[from.as_path()] & given;
                if let Some(x) = all.get_mut(to.as_path()) {
                    *x &= most
                }
            }
            if all == before {
                return all;
            }
        }
    }
    /// What a package may do, in words. None: nothing is limited.
    pub(super) fn words(&self, path: &Path) -> Option<String> {
        let has = *self.all().get(path)?;
        let names = KINDS
            .iter()
            .filter(|x| bit(x).is_some_and(|b| has & b != 0));
        let names: Vec<_> = names.copied().collect();
        self.some.then(|| match &names[..] {
            [] => "no permissions".into(),
            names => names.join(", "),
        })
    }
}
fn separate(item: &Item) -> R<bool> {
    let says = item.as_table_like().and_then(|t| t.get("separate"));
    says.map_or(Ok(false), |x| {
        x.as_bool()
            .ok_or_else(|| "separate must be true or false".into())
    })
}
fn kinds(list: &Item) -> R<u8> {
    let wrong =
        "permissions of a package must be a list of read, write, run, app_data, serve and secrets";
    let list = list.as_array().ok_or(wrong)?;
    list.iter()
        .try_fold(0, |all, x| Ok(all | x.as_str().and_then(bit).ok_or(wrong)?))
}
/// The functions that a piece of a program names.
pub(super) fn calls<'a>(b: &'a [(usize, Stmt)], out: &mut Vec<(usize, &'a str)>) {
    fn expr<'a>(line: usize, e: &'a Expr, out: &mut Vec<(usize, &'a str)>) {
        match e {
            Expr::Lit(_) | Expr::Name(_) => {}
            Expr::Dict(all) => all.iter().for_each(|(_, x)| expr(line, x, out)),
            Expr::Array(all) => all.iter().for_each(|x| expr(line, x, out)),
            Expr::Field(x, _) | Expr::Not(x) | Expr::Named(_, x) => expr(line, x, out),
            Expr::Index(a, b) | Expr::Binary(_, a, b) => {
                expr(line, a, out);
                expr(line, b, out)
            }
            // A function that is a value may be called anywhere.
            Expr::Fn(n, taken) => {
                out.push((line, n));
                taken.iter().for_each(|x| expr(line, x, out))
            }
            Expr::Apply(f, n, args) => {
                expr(line, f, out);
                if !n.is_empty() {
                    out.push((line, n))
                }
                args.iter().for_each(|x| expr(line, x, out))
            }
            Expr::Call(n, args) => {
                out.push((line, n));
                // These call the function that their last argument names.
                if parser::knows_by_name(n)
                    && let Some(Expr::Name(n)) = args.last()
                {
                    out.push((line, n))
                }
                args.iter().for_each(|x| expr(line, x, out))
            }
        }
    }
    for (line, stmt) in b {
        let line = *line;
        match stmt {
            Stmt::Import(_) | Stmt::Struct(..) | Stmt::Break | Stmt::Continue => {}
            Stmt::Def(_, f) => calls(&f.2, out),
            Stmt::Bind(_, _, _, x) | Stmt::Set(_, x) | Stmt::Return(x) | Stmt::Eval(x) => {
                expr(line, x, out)
            }
            Stmt::If(x, a, b) => {
                expr(line, x, out);
                calls(a, out);
                calls(b, out)
            }
            Stmt::While(_, x, b) | Stmt::Each(_, _, x, b) => {
                expr(line, x, out);
                calls(b, out)
            }
            Stmt::For(_, _, x, y, b) => {
                expr(line, x, out);
                expr(line, y, out);
                calls(b, out)
            }
        }
    }
}
impl Graph {
    /// The packages with a process of their own, with their names.
    pub fn apart(&self) -> impl Iterator<Item = (&Path, &str)> {
        let all = self.grants.apart.iter();
        all.map(|x| (x.as_path(), self.names[x].as_str()))
    }
    pub fn is_apart(&self, package: &Path) -> Option<&str> {
        let is = self.grants.apart.contains(package);
        is.then(|| self.names[package].as_str())
    }
    /// `[permissions]` for the process of a package: those of the project that it has too.
    /// `whole`: with the folder of the project in front of each name.
    pub fn rules_of(&self, package: &Path, whole: bool) -> R<String> {
        let has = self.grants.all()[package];
        let name = &self.names[package];
        let rules = Manifest::load(&self.root)?.rules;
        if rules.is_none() && has != 0 {
            return Err(format!(
                "separate package {name} may use {}, so tai.toml needs [permissions] that say which",
                self.grants.words(package).unwrap_or_default()
            ));
        }
        let rules = rules.unwrap_or_default();
        let may = |kind: &str| bit(kind).is_some_and(|b| has & b != 0);
        if may("run") && !rules.run.is_empty() {
            return Err(format!(
                "separate package {name} cannot start other programs"
            ));
        }
        let mut table = toml_edit::Table::new();
        let places = [("read", &rules.read), ("write", &rules.write)];
        let names = [("app_data", &rules.app_data), ("secrets", &rules.secrets)];
        for (kind, all) in places.into_iter().chain(names) {
            if !may(kind) {
                continue;
            }
            let mut list = toml_edit::Array::new();
            for x in all {
                let long = whole && matches!(kind, "read" | "write");
                let long = long.then(|| self.root.join(x));
                let text = long.as_ref().map_or(Some(x.as_str()), |x| x.to_str());
                list.push(text.ok_or("a name under [permissions] is not UTF-8")?)
            }
            table[kind] = value(list)
        }
        table["serve"] = value(may("serve") && rules.serve);
        let mut doc = DocumentMut::new();
        doc["permissions"] = Item::Table(table);
        Ok(doc.to_string())
    }
    /// The package that a file belongs to. None: the program itself.
    pub fn package<'a>(&self, file: &'a Path) -> Option<&'a Path> {
        let owner = file.ancestors().find(|p| self.edges.contains_key(*p))?;
        (owner != self.root).then_some(owner)
    }
    pub(super) fn imports<'g>(&'g self, from: &'g Path, all: &mut BTreeSet<&'g Path>) {
        if all.insert(from) {
            for dir in self.edges.get(from).into_iter().flat_map(|x| x.values()) {
                self.imports(dir, all)
            }
        }
    }
    /// Checks a program with all of its packages. `owners` has the package of each statement.
    pub fn check(&self, block: &Block, owners: &[Option<PathBuf>]) -> R<()> {
        if !self.grants.some {
            return Ok(());
        }
        let may = self.grants.all();
        let mut makers = std::collections::HashMap::new();
        for ((_, stmt), owner) in block.iter().zip(owners) {
            if let Stmt::Def(n, _) | Stmt::Struct(n, _) = stmt {
                makers.entry(n.as_str()).or_insert(owner);
            }
        }
        for (item, owner) in block.iter().zip(owners) {
            let Some(owner) = owner else { continue };
            let package = &self.names[owner];
            let (may, mut near) = (may[owner.as_path()], BTreeSet::new());
            self.imports(owner, &mut near);
            let mut found = vec![];
            calls(std::slice::from_ref(item), &mut found);
            for (line, n) in found {
                if let Some(maker) = makers.get(n) {
                    if !maker.as_deref().is_some_and(|x| near.contains(x)) {
                        return Err(format!(
                            "package {package}, line {line}: calls {n}, which is not in this package or one that it imports"
                        ));
                    }
                    continue;
                }
                for kind in needs(n) {
                    if bit(kind).is_none_or(|b| may & b == 0) {
                        return Err(format!(
                            "package {package}, line {line}: {n} needs the permission \"{kind}\", which tai.toml does not give to {package}"
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // A new built-in function must be in `needs`, or in the list of those that touch nothing
    // outside of the program.
    #[test]
    fn every_function_is_known() {
        let built_in = |n: &str| {
            check::reserved(n)
                || text::signature(n).is_some()
                || lists::direct(n).is_some()
                || bits::direct(n).is_some()
                || chart::direct(n).is_some()
                || secret::direct(n).is_some()
                || pictures::direct(n).is_some()
                || higher::gives(n).is_some()
                || files::signature(n).is_some()
                || process::signature(n).is_some()
                || frame::signature(n).is_some()
                || stats::signature(n).is_some()
                || (0..4).any(|count| nn::signature(n, count).is_some())
        };
        let mut found = BTreeSet::new();
        for file in fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_some_and(|x| x == "rs") {
                let source = read(&path).unwrap();
                let names = source.split('"').filter(|n| built_in(n));
                found.extend(names.map(str::to_owned));
            }
        }
        found.retain(|n| needs(n).is_empty());
        let listed = include_str!("../../tests/contract/harmless.txt").lines();
        assert_eq!(found, listed.map(str::to_owned).collect::<BTreeSet<_>>());
    }
    #[test]
    fn grants_only_shrink() {
        let [app, a, b] = ["app", "a", "b"].map(PathBuf::from);
        let mut g = Grants {
            some: true,
            own: [(app.clone(), ALL), (a.clone(), ALL), (b.clone(), 0b111)].into(),
            // `b` is given more by the program than by `a`.
            given: vec![
                (a.clone(), b.clone(), ALL),
                (app.clone(), b.clone(), 0b11),
                (app, a.clone(), 0b101),
            ],
            apart: BTreeSet::new(),
        };
        assert_eq!(g.all()[a.as_path()], 0b101);
        assert_eq!(g.all()[b.as_path()], 0b001);
        assert_eq!(g.words(&b).unwrap(), "read");
        g.given.push((b.clone(), a, 0));
        assert_eq!(g.words(&b).unwrap(), "no permissions");
    }
}
