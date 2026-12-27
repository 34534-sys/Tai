use super::*;
use std::{fs, path::Path};

// The parser decodes escape sequences. Reuse the literal's original spelling
// when laying out tokens, and leave all text after a comment marker intact.
pub fn spans<'a>(line: &'a str, tokens: &[(usize, String)]) -> R<Vec<(usize, &'a str)>> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut rest = unmarked(line);
    for (_, token) in tokens {
        rest = rest.trim_start();
        let start = line.len() - rest.len();
        let end = if let Some(body) = rest.strip_prefix('"') {
            let mut escaped = false;
            body.char_indices()
                .find_map(|(i, c)| {
                    if escaped {
                        escaped = false
                    } else if c == '\\' {
                        escaped = true
                    } else if c == '"' {
                        return Some(i + 2);
                    }
                    None
                })
                .ok_or("missing closing quote")?
        } else {
            token.len()
        };
        let raw = rest.get(..end).ok_or("invalid token boundary")?;
        out.push((start, raw));
        rest = &rest[end..];
    }
    Ok(out)
}
pub fn format(src: &str, indent: &str) -> R<String> {
    parse(src)?;
    arrange(src, indent)
}
/// The same for words that need not be a program.
pub fn arrange(src: &str, indent: &str) -> R<String> {
    let src = unmarked(src);
    let tokens = lex(src)?;
    let mut pos = 0;
    let mut levels = vec![0usize];
    let mut result = String::with_capacity(src.len());
    let newline = if src.contains("\r\n") { "\r\n" } else { "\n" };
    for (i, line) in src.lines().enumerate() {
        let begin = pos;
        while pos < tokens.len() - 1 && tokens[pos].0 == i + 1 {
            pos += 1
        }
        let parts = spans(line, &tokens[begin..pos])?;
        let close = parts
            .iter()
            .take_while(|(_, t)| matches!(*t, "}" | "]" | ")"))
            .count();
        let pipe = parts.first().is_some_and(|(_, t)| *t == "|>");
        let level = levels[levels.len().saturating_sub(close + 1)] + usize::from(pipe);
        if !line.trim().is_empty() {
            result.push_str(&indent.repeat(level));
        }
        let mut prev = "";
        let mut unary = false;
        let mut generic = false;
        let mut end = 0;
        for (offset, t) in parts {
            let open_type = t == "<" && matches!(prev, "Array" | "Dict");
            let tight = prev.is_empty()
                || (prev == "f" && t.starts_with('"'))
                || matches!(prev, "(" | "[" | "." | ".." | "!")
                || unary
                || matches!(t, ")" | "]" | "," | ";" | ":" | "." | "..")
                || (t == "["
                    && (prev == "]"
                        || prev == ")"
                        || (prev.starts_with(name_start)
                            && !matches!(prev, "return" | "in" | "if" | "while"))))
                || (t == "("
                    && (prev.starts_with(name_start)
                        && !matches!(prev, "return" | "if" | "while" | "in")))
                || (prev == "{" && t == "}")
                || open_type
                || (generic && (prev == "<" || t == ">"));
            if !tight {
                result.push(' ')
            }
            result.push_str(t);
            if open_type {
                generic = true
            }
            if matches!(t, ">" | ">=") {
                generic = false
            }
            unary = t == "-"
                && matches!(
                    prev,
                    "" | "("
                        | "["
                        | ","
                        | "="
                        | "+="
                        | "-="
                        | "*="
                        | "/="
                        | "return"
                        | ":"
                        | "+"
                        | "-"
                        | "*"
                        | "@"
                        | "/"
                        | "%"
                        | ">"
                        | "<"
                        | ">="
                        | "<="
                        | "=="
                        | "!="
                        | ".."
                        | "in"
                );
            match t {
                "(" | "[" | "{" => levels.push(level + 1),
                ")" | "]" | "}" if levels.len() > 1 => {
                    levels.pop();
                }
                _ => {}
            }
            end = offset + t.len();
            prev = t;
        }
        let tail = line[end..].trim_start();
        if !tail.is_empty() {
            if !prev.is_empty() {
                result.push_str("  ")
            }
            result.push_str(tail.trim_end());
        }
        result.push_str(newline);
    }
    if lex(&result)? != tokens {
        return Err("formatting would change the program".into());
    }
    Ok(result)
}
/// The one that `TAI_FRONT` asks for.
pub fn chosen() -> fn(&str, &str) -> R<String> {
    match front::wanted() {
        true => front::format,
        false => format,
    }
}
pub fn command(args: &[String]) -> R<()> {
    let usage = "usage: tai fmt FILE.tai [--check | --write]";
    let (file, mode) = match args {
        [file] => (file, ""),
        [file, mode] if matches!(mode.as_str(), "--check" | "--write") => (file, mode.as_str()),
        [mode, file] if matches!(mode.as_str(), "--check" | "--write") => (file, mode.as_str()),
        _ => return Err(usage.into()),
    };
    let path = Path::new(file);
    let src = fs::read_to_string(path).map_err(|e| format!("{file}: {}", reason(&e)))?;
    let out = chosen()(&src, "    ").map_err(|e| format!("{file}: {e}"))?;
    match mode {
        "--check" if out != src => return Err(format!("{file} needs formatting")),
        "--write" if out != src => {
            if path.is_symlink() || !path.is_file() {
                return Err("expected a regular file".into());
            }
            let permissions = fs::metadata(path).map_err(|e| e.to_string())?.permissions();
            if permissions.readonly() {
                return Err("file is read-only".into());
            }
            project::replace(path, &out)?;
            fs::set_permissions(path, permissions).map_err(|e| e.to_string())?;
        }
        "" => print!("{out}"),
        _ => {}
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sources(dir: &Path, found: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, found)
            } else if path.extension().is_some_and(|e| e == "tai") {
                let text = fs::read_to_string(&path).unwrap();
                found.push((path.display().to_string(), text))
            }
        }
    }
    // Every program in the repository, as written and with its spaces changed at random.
    #[test]
    fn keeps_the_meaning_and_settles_at_once() {
        let mut all = vec![];
        for dir in ["examples", "tests/cases"] {
            sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join(dir), &mut all)
        }
        let mut seed = 11u64;
        let mut tried = 0;
        for (name, text) in all {
            let Ok(once) = format(&text, "    ") else {
                // Some cases are meant not to parse.
                assert!(parse(&text).is_err(), "{name}");
                continue;
            };
            assert_eq!(format(&once, "    ").unwrap(), once, "{name}");
            for _ in 0..20 {
                let mut next = |n: u64| {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    (seed >> 33) % n
                };
                let tokens = lex(&text).unwrap();
                let mut messy = String::new();
                for (i, line) in text.lines().enumerate() {
                    let own: Vec<_> = tokens.iter().filter(|t| t.0 == i + 1).cloned().collect();
                    // The end marker is not in the text.
                    let own = if i + 1 == tokens.last().unwrap().0 && spans(line, &own).is_err() {
                        &own[..own.len() - 1]
                    } else {
                        &own[..]
                    };
                    let mut end = 0;
                    for (at, part) in spans(line, own).unwrap() {
                        // More space where there is some, and any space at the start.
                        if at > end || end == 0 {
                            messy += &" ".repeat(1 + next(5) as usize)
                        }
                        messy += part;
                        end = at + part.len()
                    }
                    messy += &line[end..];
                    messy += &" ".repeat(next(3) as usize);
                    messy.push('\n')
                }
                let again =
                    format(&messy, "    ").unwrap_or_else(|e| panic!("{name}: {e}\n{messy}"));
                assert_eq!(
                    again.trim_end(),
                    once.replace("\r\n", "\n").trim_end(),
                    "{name}"
                );
                tried += 1
            }
        }
        assert!(tried > 1000, "{tried}")
    }
}
