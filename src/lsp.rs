use super::*;
use serde_json::{Value as J, json};
use std::{io::BufRead, path::PathBuf};
struct Document {
    src: String,
    version: i64,
    items: editor::Symbols,
    issue: Option<editor::Issue>,
}
fn path(uri: &str) -> Option<PathBuf> {
    path_for(uri, cfg!(windows))
}
fn path_for(uri: &str, windows: bool) -> Option<PathBuf> {
    let bytes = uri.strip_prefix("file://")?.as_bytes();
    if !bytes.starts_with(b"/") {
        return None;
    }
    let mut i = 0;
    let mut out = vec![];
    while i < bytes.len() {
        if bytes[i] == b'%' {
            out.push(
                u8::from_str_radix(std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?, 16).ok()?,
            );
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let text = String::from_utf8(out).ok()?;
    // Windows URIs put a slash before the drive letter: /C:/dir/a.tai
    let b = text.as_bytes();
    if windows
        && b.len() >= 3
        && b[1].is_ascii_alphabetic()
        && b[2] == b':'
        && b.get(3).is_none_or(|c| *c == b'/')
    {
        return Some(PathBuf::from(&text[1..]));
    }
    Some(PathBuf::from(text))
}
fn range(line: usize, start: usize, end: usize) -> J {
    json!({"start":{"line":line,"character":start},"end":{"line":line,"character":end}})
}
impl Document {
    fn new(uri: &str, src: &str, version: i64) -> Self {
        let items = editor::symbols(src);
        let checked = match path(uri) {
            Some(file) => modules::load_buffer(&file, Some(src)),
            None => modules::Program::one_file(src),
        }
        .and_then(|program| program.notes(false));
        let issue = checked.err().map(|e| editor::issue(src, &e, &items));
        Self {
            src: src.into(),
            items,
            version,
            issue,
        }
    }
    fn diagnostics(&self, uri: &str) -> J {
        let diagnostics:Vec<_>=self.issue.iter().map(|d|json!({
            "range":range(d.line,d.start,d.end),"severity":1,"source":"Tai","code":d.code,"message":speak::message(&d.message)
        })).collect();
        json!({"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":uri,"version":self.version,"diagnostics":diagnostics}})
    }
    fn word(&self, pos: &J) -> Option<(&str, &editor::Symbol)> {
        let raw = self.src.lines().nth(pos["line"].as_u64()? as usize)?;
        let col = pos["character"].as_u64()? as usize;
        let tokens = lex(raw).ok()?;
        for (offset, name) in fmt::spans(raw, &tokens[..tokens.len() - 1]).ok()? {
            let start = raw[..offset].encode_utf16().count();
            if col >= start
                && col <= start + name.encode_utf16().count()
                && let Some(sym) = self.items.get(name)
            {
                return Some((name, sym));
            }
        }
        None
    }
    fn query(&self, method: &str, uri: &str, p: &J) -> J {
        match method{
            "textDocument/completion"=>J::Array(self.items.iter().map(|(name,item)|json!({"label":name,"kind":item.kind,"detail":item.detail})).collect()),
            "textDocument/hover"=>self.word(&p["position"]).map_or(J::Null,|(_,s)|json!({"contents":{"kind":"plaintext","value":s.detail}})),
            "textDocument/definition"=>self.word(&p["position"]).and_then(|(name,item)|item.def.map(|(line,col)|json!({"uri":uri,"range":range(line,col,col+name.encode_utf16().count())}))).unwrap_or(J::Null),
            "textDocument/codeAction"=>{
                if let Some(d)=&self.issue && let Some(new)=&d.replacement
                    && p["range"]["start"]["line"].as_u64()==Some(d.line as u64){
                    let change=json!({"range":range(d.line,d.start,d.end),"newText":new});
                    return json!([{"title":format!("Replace with {new}"),"kind":"quickfix","isPreferred":true,"edit":{"documentChanges":[{"textDocument":{"uri":uri,"version":self.version},"edits":[change]}]}}])
                }
                json!([])
            }
            "textDocument/formatting"=>{
                let width=p["options"]["tabSize"].as_u64().unwrap_or(4).clamp(1,16);
                let indent=if p["options"]["insertSpaces"]==false{"\t".into()}else{" ".repeat(width as usize)};
                let Ok(out)=fmt::chosen()(&self.src,&indent) else{return json!([])};
                if out==self.src{return json!([])}
                let last=self.src.rsplit('\n').next().unwrap_or("");
                let row=self.src.matches('\n').count();
                json!([{"range":{"start":{"line":0,"character":0},"end":{"line":row,"character":last.encode_utf16().count()}},"newText":out}])
            }
            _=>J::Null
        }
    }
}
fn receive(input: &mut impl BufRead) -> io::Result<Option<J>> {
    let mut size = None;
    loop {
        let mut header = String::new();
        if input.read_line(&mut header)? == 0 {
            return Ok(None);
        }
        if header.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = header.split_once(':')
            && k.eq_ignore_ascii_case("Content-Length")
        {
            size = v.trim().parse::<usize>().ok();
        }
    }
    let len = size
        .filter(|&n| n <= 32 * 1024 * 1024)
        .ok_or_else(|| io::Error::other("invalid LSP message length"))?;
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes)?;
    Ok(Some(serde_json::from_slice(&bytes)?))
}
fn send(out: &mut impl Write, message: J) -> io::Result<()> {
    let body = message.to_string();
    write!(out, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    out.flush()
}
fn run() -> io::Result<()> {
    let mut docs = HashMap::<String, Document>::new();
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let mut shutdown = false;
    while let Some(msg) = receive(&mut input)? {
        let Some(method) = msg["method"].as_str() else {
            continue;
        };
        if method == "exit" {
            break;
        }
        let p = &msg["params"];
        let td = &p["textDocument"];
        let uri = td["uri"].as_str().unwrap_or("");
        let version = td["version"].as_i64().unwrap_or(0);
        let result = match method {
            "initialize" => {
                json!({"serverInfo":{"name":"Tai","version":env!("CARGO_PKG_VERSION")},"capabilities":{"textDocumentSync":1,"hoverProvider":true,"definitionProvider":true,"documentFormattingProvider":true,"codeActionProvider":true,"completionProvider":{}}})
            }
            "shutdown" => {
                shutdown = true;
                J::Null
            }
            _ if shutdown => continue,
            "textDocument/didOpen" | "textDocument/didChange" => {
                let src = if method.ends_with("didOpen") {
                    td["text"].as_str()
                } else {
                    if docs.get(uri).is_some_and(|old| old.version >= version) {
                        continue;
                    }
                    p["contentChanges"]
                        .as_array()
                        .and_then(|v| v.last())
                        .and_then(|v| v["text"].as_str())
                };
                if let Some(text) = src {
                    let doc = Document::new(uri, text, version);
                    send(&mut out, doc.diagnostics(uri))?;
                    docs.insert(uri.into(), doc);
                }
                continue;
            }
            "textDocument/didClose" => {
                docs.remove(uri);
                send(
                    &mut out,
                    json!({"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":uri,"diagnostics":[]}}),
                )?;
                continue;
            }
            "textDocument/hover"
            | "textDocument/definition"
            | "textDocument/completion"
            | "textDocument/formatting"
            | "textDocument/codeAction" => {
                docs.get(uri).map_or(J::Null, |d| d.query(method, uri, p))
            }
            _ => {
                if let Some(id) = msg.get("id") {
                    send(
                        &mut out,
                        json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unknown method"}}),
                    )?;
                }
                continue;
            }
        };
        if let Some(id) = msg.get("id") {
            send(&mut out, json!({"jsonrpc":"2.0","id":id,"result":result}))?;
        }
    }
    Ok(())
}
pub fn serve() -> R<()> {
    run().map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::{Document, path_for};
    use std::path::PathBuf;
    #[test]
    fn a_file_that_has_no_place_yet() {
        let issue = |src: &str| Document::new("untitled:Untitled-1", src, 1).issue;
        let shape = "enum Shape { Dot, Line(x: Int) }\nfn f(s: Shape) -> Int {\n    match s {\n        Dot { return 0 }\n        Line(x) { return x }\n    }\n}\n";
        assert!(issue(&format!("{shape}print(f(Line(3)))\n")).is_none());
        assert!(issue("fn f(a, b = 2) = a + b\nprint(f(1), f(a = 1))\n").is_none());
        let wrong = issue(&format!("{shape}print(f(1))\n")).unwrap();
        assert_eq!(wrong.line, 7);
    }
    #[test]
    fn unix_file_uri() {
        assert_eq!(
            path_for("file:///tmp/a%20b.tai", false),
            Some(PathBuf::from("/tmp/a b.tai"))
        );
        assert_eq!(path_for("http://x/a.tai", false), None);
        assert_eq!(path_for("http://x/a.tai", true), None);
    }
    #[test]
    fn windows_file_uri() {
        assert_eq!(
            path_for("file:///C:/dir/a%20b.tai", true),
            Some(PathBuf::from("C:/dir/a b.tai"))
        );
        assert_eq!(
            path_for("file:///c%3A/x.tai", true),
            Some(PathBuf::from("c:/x.tai"))
        );
        // Unix keeps the leading slash
        assert_eq!(
            path_for("file:///C:/x.tai", false),
            Some(PathBuf::from("/C:/x.tai"))
        );
    }
}
