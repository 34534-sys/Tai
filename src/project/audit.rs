// `tai audit`: what the packages of a project do with the computer, and what they may.
use super::*;
use std::collections::BTreeSet;

/// What a package uses that needs a permission: that, the functions, and where they are.
fn uses(g: &Graph, dir: &Path) -> R<BTreeMap<&'static str, BTreeMap<String, String>>> {
    let mut near = BTreeSet::new();
    g.imports(dir, &mut near);
    let mut own = BTreeSet::new();
    let mut blocks = vec![];
    for package in near {
        let src = package.join("src");
        let files = fs::read_dir(&src).map_err(|e| err(&src, reason(&e)))?;
        for file in files {
            let file = file.map_err(|e| err(&src, e))?.path();
            let known = file.extension().and_then(|x| x.to_str());
            if !matches!(known, Some("tai" | "nora")) {
                continue;
            }
            let block = parse(&read(&file)?).map_err(|e| err(&file, e))?;
            for (_, s) in &block {
                if let Stmt::Def(n, _) | Stmt::Struct(n, _) = s {
                    own.insert(n.clone());
                }
            }
            if package == dir {
                blocks.push((file, block))
            }
        }
    }
    blocks.sort_by(|a, b| a.0.cmp(&b.0));
    let mut all: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
    for (file, block) in &blocks {
        let mut found = vec![];
        grants::calls(block, &mut found);
        for (line, n) in found.into_iter().filter(|x| !own.contains(x.1)) {
            for kind in grants::needs(n) {
                let file = file.file_name().unwrap_or_default().to_string_lossy();
                let place = || format!("{file}:{line}");
                let kind = all.entry(*kind).or_default();
                kind.entry(n.to_owned()).or_insert_with(place);
            }
        }
    }
    Ok(all)
}
/// What is to know about one package.
fn write(g: &Graph, name: &str, dir: &Path, out: &mut String) -> R<()> {
    let pin: Vec<_> = g.pins[name].split(' ').collect();
    let from = match pin[..] {
        [_, _, "git", commit, tag, url, ref key @ ..] => {
            let signed = key
                .first()
                .map_or("not signed".into(), |x| format!("signed by {x}"));
            format!("{url} {tag} ({}, {signed})", git::short(commit))
        }
        _ => "a folder of this computer".into(),
    };
    *out += &format!("{name} {} from {from}\n", pin[0]);
    let uses = uses(g, dir)?;
    if uses.is_empty() {
        *out += "  uses no files, programs or network\n"
    }
    let may = g.grants.words(dir);
    let has = |kind: &str| {
        may.as_ref()
            .is_none_or(|x| x.split(", ").any(|x| x == kind))
    };
    for (kind, functions) in &uses {
        let functions = functions.iter().map(|(n, place)| format!("{n} ({place})"));
        let functions: Vec<_> = functions.collect();
        let not = if has(kind) { "" } else { ", which it may not" };
        *out += &format!("  uses {kind}: {}{not}\n", functions.join(", "))
    }
    *out += &match &may {
        Some(may) => format!("  may use: {may}\n"),
        None => "  may use: everything, because tai.toml has no [permissions]\n".into(),
    };
    if g.is_apart(dir).is_some() {
        *out += "  runs in its own process\n"
    }
    let missing: Vec<_> = uses.keys().filter(|x| !has(x)).collect();
    if !missing.is_empty() {
        let list: Vec<_> = missing.iter().map(|x| format!("\"{x}\"")).collect();
        *out += &format!(
            "  to allow it, add permissions = [{}] to {name} in tai.toml\n",
            list.join(", ")
        )
    }
    Ok(())
}
pub(super) fn one(g: &Graph, name: &str) -> R<()> {
    let mut out = String::new();
    write(g, name, &g.edges[&g.root][name], &mut out)?;
    print!("{out}");
    Ok(())
}
pub(super) fn command(root: &Path) -> R<()> {
    let g = Graph::verified(&canonical(root)?, false, Purpose::Inspect)?;
    if g.pins.is_empty() {
        println!("this project has no packages");
        return Ok(());
    }
    let mut out = String::new();
    let mut all: Vec<_> = g.names.iter().filter(|x| *x.0 != g.root).collect();
    all.sort_by_key(|x| x.1);
    for (dir, name) in all {
        write(&g, name, dir, &mut out)?
    }
    print!("{out}");
    Ok(())
}
