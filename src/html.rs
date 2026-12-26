// Nodes are ordinary Tai dictionaries. Validate the tree at render time,
// including values that were modified after construction with put().
use super::{Fields, R, Rc, Str, Value};
use Value::{Bool, Dict, Int, String as Text, Struct};
pub fn known(n: &str) -> bool {
    signature(n, 0).is_some()
}
pub fn signature(n: &str, argc: usize) -> Option<(&'static [&'static str], &'static str)> {
    Some(match n {
        "element" | "component" if argc == 2 => (&["String", ""], "Dict"),
        "html_page" if argc == 2 => (&["String", ""], "String"),
        "element" => (&["String", "Dict", ""], "Dict"),
        "component" => (&["String", "String", ""], "Dict"),
        "html_page" => (&["String", "String", ""], "String"),
        "html_response" | "css_response" => (&["Int", "String"], "Dict"),
        "form_decode" => (&["String"], "Dict"),
        _ => return None,
    })
}
fn txt(s: impl Into<Str>) -> Value {
    Text(s.into())
}
fn dict(d: Fields) -> Value {
    Dict(Rc::new(d))
}
fn decode(s: &str) -> R<String> {
    let mut bytes = s.bytes();
    let mut out = Vec::with_capacity(s.len());
    while let Some(c) = bytes.next() {
        out.push(match c {
            b'+' => b' ',
            b'%' => {
                let mut digit = || {
                    bytes
                        .next()
                        .and_then(|x| (x as char).to_digit(16))
                        .ok_or("invalid percent encoding")
                };
                (digit()? * 16 + digit()?) as u8
            }
            _ => c,
        });
    }
    String::from_utf8(out).map_err(|_| "form must contain UTF-8".into())
}
fn form(s: &str) -> R<Value> {
    let mut d = Fields::new();
    for pair in s.split('&').filter(|x| !x.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if d.len() >= 256 {
            return Err("too many form fields".into());
        }
        if d.insert(decode(k)?.into(), txt(decode(v)?)).is_some() {
            return Err("duplicate form key".into());
        }
    }
    Ok(dict(d))
}
const LIMIT: usize = 8 * 1024 * 1024;
struct Page {
    out: String,
    left: usize,
}
impl Page {
    fn add(&mut self, s: &str) -> R<()> {
        if s.len() > LIMIT - self.out.len() {
            return Err("HTML exceeds 8 MiB".into());
        }
        self.out.push_str(s);
        Ok(())
    }
    fn escape(&mut self, s: &str) -> R<()> {
        let mut start = 0;
        for (i, b) in s.bytes().enumerate() {
            let replacement = match b {
                b'&' => "&amp;",
                b'<' => "&lt;",
                b'>' => "&gt;",
                b'"' => "&quot;",
                39 => "&#39;",
                0 => return Err("NUL in HTML".into()),
                _ => continue,
            };
            self.add(&s[start..i])?;
            self.add(replacement)?;
            start = i + 1;
        }
        self.add(&s[start..])
    }
    fn link(&mut self, path: &str) -> R<()> {
        if !path.is_empty() {
            local(path)?;
            self.add("<link rel=\"stylesheet\" href=\"")?;
            self.escape(path)?;
            self.add("\">")?;
        }
        Ok(())
    }
    fn attrs(&mut self, all: &Value) -> R<()> {
        for (k, v) in all.parts().into_iter().flatten() {
            if !matches!(
                k,
                "id" | "class"
                    | "title"
                    | "role"
                    | "lang"
                    | "dir"
                    | "tabindex"
                    | "for"
                    | "type"
                    | "name"
                    | "value"
                    | "placeholder"
                    | "min"
                    | "max"
                    | "step"
                    | "rows"
                    | "cols"
                    | "required"
                    | "readonly"
                    | "checked"
                    | "selected"
                    | "disabled"
                    | "hidden"
                    | "multiple"
                    | "autocomplete"
                    | "maxlength"
                    | "inputmode"
                    | "method"
                    | "action"
                    | "href"
                    | "src"
                    | "alt"
                    | "width"
                    | "height"
                    | "colspan"
                    | "scope"
                    | "open"
            ) && !((k.starts_with("aria-") || k.starts_with("data-"))
                && k.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
            {
                return Err(format!("unsupported HTML attribute {k}"));
            }
            if matches!(k, "action" | "href" | "src") {
                let Text(path) = v else {
                    return Err("expected a local URL".into());
                };
                local(path)?;
            }
            if matches!(v, Bool(false)) {
                continue;
            }
            self.add(" ")?;
            self.add(k)?;
            if matches!(v, Bool(true)) {
                continue;
            }
            self.add("=\"")?;
            match v {
                Text(s) => self.escape(s)?,
                Int(_) | Value::F64(_) | Value::F32(_) => self.add(&v.show())?,
                _ => return Err("expected scalar HTML attribute".into()),
            }
            self.add("\"")?;
        }
        Ok(())
    }
    fn render(&mut self, v: &Value, depth: usize) -> R<()> {
        if depth > 64 || self.left == 0 {
            return Err("HTML tree too large".into());
        }
        self.left -= 1;
        match v {
            Text(s) => self.escape(s),
            Int(_) | Bool(_) | Value::F32(_) | Value::F64(_) => self.add(&v.show()),
            Value::Array(a) => {
                for child in a.iter() {
                    self.render(&child, depth + 1)?
                }
                Ok(())
            }
            Dict(_) | Struct(_) if !v.is_case() => {
                let (Some(Text(tag)), Some(attrs), Some(children)) =
                    (v.part("tag"), v.part("attrs"), v.part("children"))
                else {
                    return Err("expected HTML node".into());
                };
                if tag.as_str() == super::chart::TAG {
                    return self.add(&super::chart::draw(v)?);
                }
                let shadow = matches!(attrs, Text(_));
                if shadow {
                    if !tag.contains('-')
                        || !tag.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                        || !tag
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    {
                        return Err("expected component name such as tai-card".into());
                    }
                } else if !matches!(
                    tag.as_str(),
                    "main"
                        | "section"
                        | "article"
                        | "aside"
                        | "header"
                        | "footer"
                        | "nav"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "div"
                        | "span"
                        | "p"
                        | "b"
                        | "i"
                        | "em"
                        | "strong"
                        | "small"
                        | "code"
                        | "pre"
                        | "label"
                        | "button"
                        | "input"
                        | "textarea"
                        | "select"
                        | "option"
                        | "form"
                        | "fieldset"
                        | "legend"
                        | "output"
                        | "a"
                        | "img"
                        | "ol"
                        | "ul"
                        | "li"
                        | "dl"
                        | "dt"
                        | "dd"
                        | "table"
                        | "thead"
                        | "tbody"
                        | "tr"
                        | "th"
                        | "td"
                        | "caption"
                        | "hr"
                        | "br"
                        | "details"
                        | "summary"
                        | "progress"
                        | "figure"
                        | "figcaption"
                        | "time"
                ) {
                    return Err(format!("unsupported HTML element {tag}"));
                }
                self.add("<")?;
                self.add(tag)?;
                match attrs {
                    Dict(_) | Struct(_) if !attrs.is_case() => self.attrs(attrs)?,
                    Text(_) => {}
                    _ => return Err("invalid attributes".into()),
                }
                self.add(">")?;
                if matches!(tag.as_str(), "input" | "img" | "hr" | "br") {
                    if matches!(children,Text(s) if s.is_empty())
                        || matches!(children,Value::Array(a) if a.len()==0)
                    {
                        return Ok(());
                    }
                    return Err("void element must have empty children".into());
                }
                if let Text(path) = attrs {
                    self.add("<template shadowrootmode=\"open\">")?;
                    self.link(path)?
                }
                self.render(children, depth + 1)?;
                if shadow {
                    self.add("</template>")?
                }
                self.add("</")?;
                self.add(tag)?;
                self.add(">")
            }
            _ => Err("invalid HTML child".into()),
        }
    }
}
fn local(path: &str) -> R<()> {
    if !(path.starts_with('/') || path.starts_with('#'))
        || path.starts_with("//")
        || path.bytes().any(|b| b <= 32 || b == 92 || b == 127)
    {
        return Err("expected /local or #fragment URL".into());
    }
    Ok(())
}
pub fn call(n: &str, v: &[Value]) -> R<Value> {
    match (n, v) {
        ("element" | "component" | "html_page", [first, children]) => {
            let opt = if n == "element" {
                dict(Fields::new())
            } else {
                txt("")
            };
            call(n, &[first.clone(), opt, children.clone()])
        }
        ("element", [tag @ Text(_), attrs @ (Dict(_) | Struct(_)), children])
        | ("component", [tag @ Text(_), attrs @ Text(_), children]) => Ok(dict(Fields::from([
            ("tag".into(), tag.clone()),
            ("attrs".into(), attrs.clone()),
            ("children".into(), children.clone()),
        ]))),
        ("html_page", [Text(title), Text(css), children]) => {
            let mut p = Page {
                out: String::with_capacity(1024),
                left: 100_000,
            };
            p.add("<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>")?;
            p.escape(title)?;
            p.add("</title>")?;
            p.link(css)?;
            p.add("</head><body>")?;
            p.render(children, 0)?;
            p.add("</body></html>")?;
            Ok(txt(p.out))
        }
        ("form_decode", [Text(s)]) => form(s),
        ("html_response" | "css_response", [Int(code @ 200..=599), body @ Text(_)]) => {
            Ok(dict(Fields::from([
                ("status".into(), Int(*code)),
                ("body".into(), body.clone()),
                ("json".into(), Bool(false)),
                (
                    "format".into(),
                    txt(if n == "html_response" { "html" } else { "css" }),
                ),
            ])))
        }
        _ => Err(format!("invalid {n} arguments or status")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn form_encoding() {
        let Dict(d) = form("msg=Tai+%26+%E0%B9%84%E0%B8%97%E0%B8%A2&eq=a%3Db").unwrap() else {
            panic!()
        };
        assert!(d.get("msg") == Some(&txt("Tai & ไทย")));
        assert!(d.get("eq") == Some(&txt("a=b")));
        for v in ["x=%", "x=%fz", "x=%ff", "x=a&%78=b"] {
            assert!(form(v).is_err())
        }
        assert!(form(&"a&".repeat(300)).is_err());
    }
    #[test]
    fn escaped_nodes() {
        let card = call(
            "element",
            &[
                txt("p"),
                dict(Fields::from([("title".into(), txt("a\"&"))])),
                txt("<ไทย>"),
            ],
        )
        .unwrap();
        let Text(page) = call("html_page", &[txt("<x>"), card]).unwrap() else {
            panic!()
        };
        assert!(page.contains("<title>&lt;x&gt;</title>"));
        assert!(page.contains("<p title=\"a&quot;&amp;\">&lt;ไทย&gt;</p>"));
    }
    #[test]
    fn reject_invalid_nodes() {
        for (tag, k, v) in [
            ("a", "href", "//other"),
            ("p", "onclick", "x"),
            ("input", "id", "x"),
            ("bad tag", "id", "x"),
        ] {
            let node = call(
                "element",
                &[
                    txt(tag),
                    dict(Fields::from([(k.into(), txt(v))])),
                    txt("child"),
                ],
            )
            .unwrap();
            assert!(call("html_page", &[txt(""), node]).is_err());
        }
        let mut node = txt("");
        for _ in 0..66 {
            node = call("element", &[txt("div"), node]).unwrap()
        }
        assert!(call("html_page", &[txt(""), node]).is_err());
    }
}
