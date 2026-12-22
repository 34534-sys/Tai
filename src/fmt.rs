use super::*;
use std::{fs, path::Path};

// The parser decodes escape sequences. Reuse the literal's original spelling
// when laying out tokens, and leave all text after a comment marker intact.
pub fn spans<'a>(line: &'a str, tokens: &[(usize, String)]) -> R<Vec<(usize, &'a str)>> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut rest = line;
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
pub fn command(args: &[String]) -> R<()> {
    let usage = "usage: tai fmt FILE.tai [--check | --write]";
    let (file, mode) = match args {
        [file] => (file, ""),
        [file, mode] if matches!(mode.as_str(), "--check" | "--write") => (file, mode.as_str()),
        [mode, file] if matches!(mode.as_str(), "--check" | "--write") => (file, mode.as_str()),
        _ => return Err(usage.into()),
    };
    let path = Path::new(file);
    let src = fs::read_to_string(path).map_err(|e| format!("{file}: {e}"))?;
    let out = format(&src, "    ").map_err(|e| format!("{file}: {e}"))?;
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
