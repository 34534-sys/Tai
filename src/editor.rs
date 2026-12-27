use super::*;
use std::collections::BTreeMap;

#[derive(PartialEq, Debug)]
pub struct Symbol {
    pub detail: String,
    pub kind: u8,
    pub def: Option<(usize, usize)>,
}
pub type Symbols = BTreeMap<String, Symbol>;
const FUNCTIONS: &str = "read_image write_image overwrite_image resize_image chart svg secret secret_env reveal same_secret secure_random app_data_dir window window_test db_open db_execute db_many db_write db_frame db_query db_begin db_commit db_rollback db_close element component html_page html_response css_response form_decode serve serve_n json_response text_response dense conv max_pool batch_norm dropout sequential train sigmoid softmax tanh save overwrite_model load load_onnx accuracy print len has put push set_at csv_rows parallel_map assert assert_eq read_async await_text args read_text trim upper lower int round fixed replace starts_with ends_with slice sort max min keys values input exists is_dir list_dir list_files file_name file_stem file_ext make_dir copy_file move_file overwrite_text run run_live write_text split join contains parse_int parse_float str json_encode json_decode csv_decode csv_encode attempt fail mean median sd variance summary zscore quantile cor lm predict column inner_join left_join semi_join anti_join is_na na drop_na fill_na read_csv_as write_csv overwrite_csv mutate scan_csv scan_csv_as read_csv dataframe nrow ncol names select summarize group_by arrange head filter map reduce sort_by bit_and bit_or bit_xor bit_not shift_left shift_right hex parse_hex codes from_codes to_bytes from_bytes read_bytes write_bytes overwrite_bytes";
fn info(name: &str) -> String {
    let usage = match name {
        "step" => "step(loss, learning_rate) -> Float64 (updates all connected parameters)",
        "parameter" => "parameter(number or tensor) -> Tensor",
        "grad" => "grad(parameter) -> Tensor",
        "backward" => "backward(loss) -> Unit",
        "update" => "update(parameter, learning_rate) -> Unit",
        "detach" => "detach(tensor) -> Tensor",
        "zero_grad" => "zero_grad(parameter) -> Unit",
        "mse" => "mse(prediction, target) -> Tensor",
        "tensor_sum" => "tensor_sum(tensor) -> Tensor",
        "tensor_mean" => "tensor_mean(tensor) -> Tensor",
        "set_device" => "set_device(\"auto\" | \"cpu\" | \"metal\")",
        "metal_available" => "metal_available() -> Bool",
        "last_backend" => "last_backend() -> String",
        "device" => "device() -> String",
        "to_metal" => "to_metal(tensor) -> Tensor",
        "to_cpu" => "to_cpu(tensor) -> Tensor",
        "tensor" => "tensor([[1, 2], [3, 4]]) -> Tensor",
        "matmul" => "left @ right or matmul(left, right)",
        "reshape" => "reshape(tensor, dimensions) -> Tensor",
        "tensor_at" => "tensor_at(tensor, indices) -> Float32",
        "tensor_fill" => "tensor_fill(dimensions, number) -> Tensor",
        "shape" => "shape(tensor) -> Array<Int>",
        "flatten" => "flatten(tensor) -> Array<Float64>, or flatten() -> Layer",
        "relu" => "relu(tensor) -> Tensor",
        "transpose" => "transpose(tensor) -> Tensor (swap last two axes)",
        "select" => "df |> select(category, price)",
        "mutate" => "df |> mutate(total = price * qty)",
        "group_by" => "df |> group_by(region, category)",
        "summarize" => "df |> summarize(total = sum(price), orders = count())",
        "arrange" => "df |> arrange(category, desc(price)), or arrange(name, order = \"thai\")",
        "fill_na" => "df |> fill_na(price, 0)",
        "drop_na" => "df |> drop_na(price)",
        "print" => "print(values...) -> Unit",
        "int" => "int(number) -> Int (drops the fraction)",
        "round" => "round(number) -> Int (halves go away from zero)",
        "fixed" => "fixed(number, digits) -> String",
        "replace" => "replace(text, old, new) -> String",
        "starts_with" => "starts_with(text, part) -> Bool",
        "ends_with" => "ends_with(text, part) -> Bool",
        "bit_and" => "bit_and(12, 10) -> Int (the bits that both have)",
        "bit_or" => "bit_or(12, 10) -> Int (the bits that one of them has)",
        "bit_xor" => "bit_xor(12, 10) -> Int (the bits that only one of them has)",
        "bit_not" => "bit_not(number) -> Int (all bits the other way)",
        "shift_left" => "shift_left(number, places) -> Int (0 to 63 places)",
        "shift_right" => "shift_right(number, places) -> Int (0 to 63 places, the sign stays)",
        "hex" => "hex(255) -> String, or hex(number, digits)",
        "parse_hex" => "parse_hex(\"ff\") -> Int",
        "codes" => "codes(text) -> Array<Int> (the Unicode number of each character)",
        "from_codes" => "from_codes([72, 105]) -> String",
        "to_bytes" => "to_bytes(text) -> Array<Int> (0 to 255 each, in UTF-8)",
        "from_bytes" => "from_bytes([72, 105]) -> String",
        "read_bytes" => "read_bytes(path) -> Array<Int> (0 to 255 each)",
        "write_bytes" => "write_bytes(path, [0, 255]) (the file must be new)",
        "overwrite_bytes" => "overwrite_bytes(path, [0, 255]) (a new or an old file)",
        "map" => "map(items, fn(x) = x * 2) -> Array (what the function gives for each item)",
        "filter" => {
            "filter(items, fn(x) = x > 1) -> Array, or df |> filter(price > 100) for a table"
        }
        "reduce" => "reduce(items, 0, fn(sum, x) = sum + x) -> the last result",
        "sort_by" => "sort_by(items, fn(x) = len(x)) -> Array (from the lowest key to the highest)",
        "chart" => {
            "chart(\"line\", x, y, title = \"...\", x_title = \"...\", y_title = \"...\") -> Dict for html_page, a window or svg (also \"bar\", \"scatter\" and \"histogram\")"
        }
        "secret" => "secret(text) -> Secret, which print and str do not show",
        "secret_env" => "secret_env(\"API_KEY\") -> Secret from an environment variable",
        "reveal" => "reveal(secret) -> String, the text itself",
        "same_secret" => {
            "same_secret(a, b) -> Bool, as slow for a wrong guess as for the right one"
        }
        "secure_random" => "secure_random(count) -> Array<Int>, bytes that nobody can guess",
        "svg" => {
            "svg(chart) -> String, e.g. write_text(\"sales.svg\", svg(chart(\"bar\", names, values)))"
        }
        "sort" => "sort(items) -> Array (from low to high), or sort(names, order = \"thai\")",
        "max" => "max(items) or max(a, b) -> the largest value",
        "min" => "min(items) or min(a, b) -> the smallest value",
        "keys" => "keys(dict) -> Array<String> (from a to z)",
        "values" => "values(dict) -> Array (in the order of keys)",
        "input" => "input(question) -> String (one line from the keyboard)",
        "slice" => "slice(items, start, end) -> String or Array (end is not included)",
        "app_data_dir" => "app_data_dir(name: String) -> String",
        "window" => "window(config: Dict, handler) -> Dict",
        "window_test" => "window_test(config: Dict, events: Array, handler) -> Dict",
        "db_open" => "db_open(path: String) -> Database",
        "db_execute" => "db_execute(db: Database, sql: String, params: Array) -> Int",
        "db_many" => "db_many(db: Database, sql: String, rows: Array<Array>) -> Int",
        "db_write" => "db_write(db: Database, table: String, df: DataFrame) -> Int",
        "db_frame" => "db_frame(db: Database, sql: String, params: Array) -> DataFrame",
        "db_query" => "db_query(db: Database, sql: String, params: Array) -> Array<Dict>",
        "db_begin" => "db_begin(db: Database) -> Unit",
        "db_commit" => "db_commit(db: Database) -> Unit",
        "db_rollback" => "db_rollback(db: Database) -> Unit",
        "db_close" => "db_close(db: Database) -> Unit",
        "element" => "element(tag: String, [attributes: Dict,] children) -> Dict",
        "component" => "component(name: String, [stylesheet: String,] children) -> Dict",
        "html_page" => "html_page(title: String, [stylesheet: String,] children) -> String",
        "html_response" => "html_response(status: Int, html: String) -> Dict",
        "css_response" => "css_response(status: Int, css: String) -> Dict",
        "form_decode" => "form_decode(encoded: String) -> Dict",
        "serve" => "serve(port: Int, handler) -> Unit",
        "serve_n" => "serve_n(port: Int, count: Int, handler) -> Unit",
        "json_response" => "json_response(status: Int, value) -> Dict",
        "text_response" => "text_response(status: Int, text: String) -> Dict",
        "parallel_map" => "parallel_map(start, end, function) -> Array<Int>",
        "csv_rows" => "for row in csv_rows(path) { ... }",
        "lm" => "lm(x, y) -> Dict",
        "predict" => "predict(model, inputs) -> Tensor (network) or Float64 (lm)",
        "train" => {
            "train(model, x, y, epochs = 100, batch_size = 32, optimizer = \"adam\", lr = 0.01, device = \"auto\") -> Float64"
        }
        "copy_file" => "copy_file(from: String, to: String) -> Unit (never replaces a file)",
        "move_file" => "move_file(from: String, to: String) -> Unit (never replaces a file)",
        "overwrite_text" => {
            "overwrite_text(path: String, text: String) -> Unit (replaces the file)"
        }
        "run" => "run(program: String, args: Array<String>) -> Dict with code, output and error",
        "run_live" => {
            "run_live(program: String, args: Array<String>) -> Int (output goes to the terminal)"
        }
        "dense" => "dense(inputs, outputs) -> Layer",
        "read_image" => {
            "read_image(path) -> Tensor of [channels, rows, columns], values 0 to 1 (PNG or JPEG)"
        }
        "write_image" => "write_image(path, picture) (.png or .jpg, the file must be new)",
        "overwrite_image" => "overwrite_image(path, picture) (a new or an old file)",
        "resize_image" => "resize_image(picture, rows, columns) -> Tensor",
        "conv" => {
            "conv(inputs, outputs, size, stride = 1, padding = 0) -> Layer (pictures of [count, channels, rows, columns])"
        }
        "max_pool" => "max_pool(size, stride = size) -> Layer",
        "batch_norm" => "batch_norm(channels) -> Layer",
        "dropout" => "dropout(rate) -> Layer (only while it trains)",
        "sequential" => "sequential([dense(2, 8), relu(), dense(8, 1)]) -> Model",
        "load" => "load(path) -> Model",
        "load_onnx" => "load_onnx(path) -> Model that only predicts",
        "save" => "save(model, path) -> Unit (never replaces a file)",
        "overwrite_model" => "overwrite_model(model, path) -> Unit (replaces the file)",
        "write_csv" => "write_csv(df, path) -> Unit (never replaces a file)",
        "overwrite_csv" => "overwrite_csv(df, path) -> Unit (replaces the file)",
        "contains" => "contains(text, part) or contains(items, value) -> Bool",
        "accuracy" => "accuracy(predictions, targets) -> Float64",
        "quantile" => "quantile(values, probability) -> Float64",
        n if frame::is_join(n) => return format!("left |> {n}(right, key)"),
        _ => {
            if let Some((args, out)) = data::signature(name)
                .or_else(|| frame::signature(name))
                .or_else(|| stats::signature(name))
                .or_else(|| text::signature(name))
                .or_else(|| files::signature(name))
                .or_else(|| process::signature(name))
            {
                let arglist = args
                    .iter()
                    .map(|a| if a.is_empty() { "value" } else { a })
                    .collect::<Vec<_>>()
                    .join(", ");
                return format!(
                    "{name}({arglist}) -> {}",
                    if out.is_empty() { "value" } else { out }
                );
            }
            return format!("{name}(...)");
        }
    };
    usage.into()
}
pub fn symbols(src: &str) -> Symbols {
    let mut out = Symbols::new();
    for n in FUNCTIONS
        .split_whitespace()
        .chain(math::BUILTINS.iter().copied())
        .chain(math::TRAINING.iter().copied())
        .chain(metal::FUNCTIONS.iter().copied())
    {
        out.insert(
            n.into(),
            Symbol {
                detail: info(n),
                kind: 3,
                def: None,
            },
        );
    }
    for name in "fn return if else match while for in break continue var struct enum import use true false Int Bool String Array Dict Unit Model Layer Tensor Matrix Float32 Float64 ReadTask Database Secret DataFrame CsvScan Missing".split_whitespace(){
        out.insert(name.into(),Symbol{detail:name.into(),kind:14,def:None});
    }
    out.extend(match front::wanted() {
        true => front::symbols(src).unwrap_or_default(),
        false => own_symbols(src),
    });
    out
}
/// The names that the program makes. Later ones take the place of earlier ones. A line that is
/// not finished hides only its own.
pub fn own_symbols(src: &str) -> Symbols {
    let mut out = Symbols::new();
    let mut inside: Option<i32> = None;
    for (line, raw) in src.lines().enumerate() {
        let Ok(tokens) = lex(raw) else { continue };
        let Ok(parts) = fmt::spans(raw, &tokens[..tokens.len() - 1]) else {
            continue;
        };
        // The cases of an `enum`: a name after `{`, `,` or `)`, or at the start of a line.
        if matches!(parts.as_slice(), [(_, "enum"), _, (_, "{"), ..]) {
            inside = Some(0)
        }
        if let Some(open) = &mut inside {
            for (i, (offset, name)) in parts.iter().enumerate() {
                match *name {
                    "{" | "(" => *open += 1,
                    "}" | ")" => *open -= 1,
                    name if *open == 1 && name.starts_with(name_start) => {
                        let end = parts[i..].iter().find(|x| x.1 == ")");
                        let end = match parts.get(i + 1) {
                            Some((_, "(")) => end.map_or(raw.len(), |x| x.0 + 1),
                            _ => offset + name.len(),
                        };
                        let detail = raw[*offset..end].to_owned();
                        let def = Some((line, raw[..*offset].encode_utf16().count()));
                        out.insert(
                            name.to_owned(),
                            Symbol {
                                kind: 20,
                                detail,
                                def,
                            },
                        );
                    }
                    _ => {}
                }
                if *open == 0 && *name == "}" {
                    inside = None;
                    break;
                }
            }
        }
        let (i, kind) = match parts.as_slice() {
            [(_, "fn"), _, ..] => (1, 3),
            [(_, "struct"), _, ..] => (1, 22),
            [(_, "enum"), _, (_, "{"), ..] => (1, 13),
            [(_, "var" | "for"), _, ..] => (1, 6),
            [(_, name), (_, "=" | ":"), ..] if name.starts_with(name_start) => (0, 6),
            _ => continue,
        };
        let (offset, name) = parts[i];
        if !name.starts_with(name_start) {
            continue;
        }
        let detail = raw[..head(raw)].trim().to_owned();
        let def = Some((line, raw[..offset].encode_utf16().count()));
        out.insert(name.to_owned(), Symbol { kind, detail, def });
    }
    out
}
/// Where the first line of a definition says what is inside. The values that parameters have
/// come before that.
fn head(raw: &str) -> usize {
    let (mut open, mut text) = (0, false);
    let end = raw.char_indices().find(|&(_, c)| {
        match c {
            '"' => text = !text,
            '(' if !text => open += 1,
            ')' if !text => open -= 1,
            _ => {}
        }
        !text && open == 0 && matches!(c, '{' | '=' | '#')
    });
    end.map_or(raw.len(), |(i, _)| i)
}
/// The one that a mistyped name most likely means.
pub fn nearest<'a>(n: &str, all: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let limit = match n.chars().count() {
        0..=1 => 0,
        2..=3 => 1,
        _ => 2,
    };
    let all = all.filter(|x| x.len() <= 128 && n.len() <= 128);
    let all = all.map(|x| (distance(n, x), x));
    all.filter(|x| x.0 <= limit).min().map(|x| x.1)
}
fn distance(a: &str, b: &str) -> usize {
    let mut row = (0..=b.chars().count()).collect::<Vec<_>>();
    for (i, x) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, y) in b.chars().enumerate() {
            let cost = (prev + usize::from(x != y)).min(1 + row[j].min(row[j + 1]));
            prev = row[j + 1];
            row[j + 1] = cost;
        }
    }
    row[row.len() - 1]
}
pub struct Issue {
    pub code: &'static str,
    byte_start: usize,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub message: String,
    pub replacement: Option<String>,
}
// Ignore escaped braces and ordinary quoted text when choosing a quick fix.
fn occurrence(spans: &[(usize, &str)], word: &str) -> Option<usize> {
    for (i, &(pos, t)) in spans.iter().enumerate() {
        if t == word {
            return Some(pos);
        }
        if i > 0 && spans[i - 1].1 == "f" && t.starts_with('"') {
            let mut chars = t.char_indices().peekable();
            let (mut inside, mut name) = (false, true);
            while let Some((at, c)) = chars.next() {
                match c {
                    '{' if !inside => inside = chars.next_if(|(_, c)| *c == '{').is_none(),
                    '}' => inside = false,
                    // Where a name starts, and all of it is this word.
                    _ if inside && !name && t[at..].starts_with(word) => {
                        let next = t[at + word.len()..].chars().next();
                        if !next.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                            return Some(pos + at);
                        }
                    }
                    _ => {}
                }
                name = c.is_alphanumeric() || c == '_' || c == '.';
            }
        }
    }
    None
}
/// Whether the program gives `name` its value outside of the function that holds `line`.
fn outer(src: &str, line: usize, name: &str) -> bool {
    let lines = src.lines().collect::<Vec<_>>();
    let inside = lines[..=line.min(lines.len().saturating_sub(1))]
        .iter()
        .rev()
        .find(|l| !l.starts_with([' ', '\t', '}']))
        .is_some_and(|l| l.starts_with("fn "));
    inside
        && lines.iter().any(|l| {
            let l = l.strip_prefix("var ").unwrap_or(l);
            l.strip_prefix(name)
                .is_some_and(|rest| rest.trim_start().starts_with('='))
        })
}
/// Help for what people bring from other languages, found in the line of the error. It uses
/// the names in that line where it can.
fn habit(raw: &str, detail: &str) -> Option<String> {
    const PARTS: &str = "Nothing to import, write the function itself, e.g. sqrt(2) or random()";
    let help = |text: &str| Some(text.to_owned());
    if let Some((_, rest)) = detail
        .split_once("unknown function '")
        .or_else(|| detail.split_once("unknown variable '"))
    {
        return help(match rest.split('\'').next()? {
            n @ ("math" | "random" | "json" | "csv" | "os" | "sys" | "io")
                if raw.contains(&format!("{n}.")) =>
            {
                PARTS
            }
            "count" => "Write nrow(df) for the number of rows, or summarize(n = count())",
            "println" | "printf" | "puts" | "echo" | "console" | "printn" => {
                r#"Write print("Hello")"#
            }
            "strip" => "Write trim(text)",
            "sorted" => "Write sort(items)",
            "length" | "size" => "Write len(items)",
            "enumerate" => "Write for i, item in items { print(i, item) }",
            "string" => "Write str(value)",
            "open" => r#"Write read_text("file.txt") or write_text("file.txt", text)"#,
            "format" => "Write fixed(3.14159, 2) for a number with 2 decimals",
            "list" | "set" | "tuple" => "Write a list as [1, 2, 3]",
            "lambda" => "Write a function without a name as fn(x) = x * 2",
            "remove" | "delete" | "del" | "pop" => {
                "Keep what you want in a new list, e.g. if x != 2 { out = push(out, x) }"
            }
            "range" => "Write for i in 0..3 { print(i) }",
            "append" => "Write items = push(items, value)",
            "csv_rows" => "Use it in a loop, e.g. for row in csv_rows(path) { print(row) }",
            "float" => r#"Write parse_float("1.5") for text, or f64(2) for a number"#,
            "True" | "False" => "Write true or false",
            "None" | "null" | "nil" => "Tai has no empty value. In a table, na() is a missing one",
            name if ["mean", "median", "sd", "sum", "max", "min"]
                .iter()
                .any(|f| raw.contains(&format!("{f}({name})"))) =>
            {
                "Calculate it from the column first, e.g. m = mean(df.price), then filter(price > m)"
            }
            _ => return None,
        });
    }
    if let Some(name) = detail
        .strip_prefix("module '")
        .and_then(|rest| rest.strip_suffix("' not found"))
    {
        return help(match name {
            "math" | "random" | "json" | "csv" | "os" | "sys" | "io" | "statistics" | "sqlite3" => {
                PARTS
            }
            "numpy" | "np" | "pandas" | "pd" | "torch" | "sklearn" | "tensorflow" => {
                r#"Tables and models are part of Tai, e.g. read_csv("data.csv")"#
            }
            _ => "Put the file next to this one, or add a package with tai add PATH",
        });
    }
    let tokens = lex(raw).ok()?;
    let spans = fmt::spans(raw, &tokens[..tokens.len() - 1]).ok()?;
    let word = |i: usize| spans.get(i).map_or("", |w| w.1);
    let pair = |a: &str, b: &str| spans.windows(2).any(|w| w[0].1 == a && w[1].1 == b);
    let has = |all: &[&str]| spans.iter().any(|w| all.contains(&w.1));
    // The text from one word up to another.
    let text = |from: usize, to: usize| {
        let (start, end) = (spans.get(from)?.0, spans.get(to.checked_sub(1)?)?);
        raw.get(start..end.0 + end.1.len())
            .filter(|t| t.len() <= 60)
    };
    if let Some((name, _)) = detail
        .strip_prefix("missing column '")
        .and_then(|rest| rest.split_once('\''))
    {
        if let Some(op) = ["==", "!="].into_iter().find(|op| pair(op, name)) {
            return Some(format!("Put text between double quotes: {op} \"{name}\""));
        }
        if has(&["mutate"]) && has(&["+"]) && raw.contains('"') {
            return help(
                "mutate calculates with numbers. Fill a list of text in a loop, then mutate(full = items)",
            );
        }
        return None;
    }
    if detail == "expected identifier" && pair("(", "-") && has(&["arrange"]) {
        return help("Write arrange(desc(price)) for the highest first");
    }
    if detail.starts_with("expected '=', found") && has(&["summarize"]) {
        return help("Give each result a name, e.g. summarize(average = mean(price))");
    }
    if detail.starts_with("expected ')', found ','") && has(&["mutate"]) {
        return help("Make one column at a time: df |> mutate(a = x + 1) |> mutate(b = x * 2)");
    }
    if detail == "[ ] = changes an Array or Dict, got DataFrame" {
        return Some(format!(
            "Write {0} = {0} |> mutate(price = values), with one value for each row",
            word(0)
        ));
    }
    if detail.starts_with("JSON cannot encode a task") {
        return help(r#"For a table, encode its columns, e.g. json_encode({"price": df.price})"#);
    }
    if detail == "expected comparison after filter column" && has(&["contains", "starts_with"]) {
        return help(
            "Make a list with true or false for each row in a loop first, then df |> filter(keep)",
        );
    }
    if let Some(name) = detail.strip_prefix("unknown type ") {
        return help(match name.to_ascii_lowercase().as_str() {
            "int" | "integer" | "i64" | "long" => "Write Int, e.g. fn double(x: Int) -> Int",
            "float" | "double" | "f64" | "number" | "real" => {
                "Write Float64, e.g. fn half(x: Float64) -> Float64"
            }
            "str" | "string" | "text" | "char" => "Write String, e.g. fn hi(name: String)",
            "bool" | "boolean" => "Write Bool, e.g. fn even(x: Int) -> Bool",
            "list" | "array" | "vec" | "tuple" => "Write Array, e.g. fn total(items: Array)",
            "map" | "dict" | "object" | "hashmap" => "Write Dict, e.g. fn show(d: Dict)",
            _ => {
                "Types are Int, Float64, Bool, String, Array, Dict, DataFrame and your own structs"
            }
        });
    }
    if detail.starts_with("invalid training option") {
        return help("The options are epochs, batch_size, lr, optimizer and shuffle");
    }
    if detail.starts_with("model expects ") && has(&["predict"]) {
        return help("Give a list of rows, also for one row, e.g. predict(model, [[1, 2]])");
    }
    if detail == "invalid Int" || detail == "expected finite Float64" && has(&["parse_float"]) {
        return help(
            "The text is not such a number. Check it first with r = attempt(parse_int(text)) and r.ok",
        );
    }
    if detail.starts_with("column '") && detail.ends_with(" in the second") {
        return help(
            r#"Read both the same way, e.g. read_csv_as("a.csv", {"id": "String", "price": "Float64"})"#,
        );
    }
    if detail == "join expects strings" {
        return help("Fill a list with str(x) for each item first, or use str(items)");
    }
    if detail == "index out of bounds" {
        return pair("[", "-")
            .then(|| help("The last item is items[len(items) - 1]"))
            .flatten();
    }
    if detail == "expected identifier" {
        return match () {
            _ if has(&["'"]) => help(r#"Put text between double quotes, e.g. "Hello""#),
            _ if pair("*", "*") => help("Write pow(2, 3) for 2 * 2 * 2"),
            _ if pair("/", "*") || word(0) == "/*" => help("Start each line of a comment with #"),
            _ if pair("=", "if") => help(
                "Write if with { }, e.g. if x > 0 { y = 1 } else { y = 2 }, and var y = 0 before",
            ),
            _ if has(&["lambda"]) => help("Write a function without a name as fn(x) = x * 2"),
            _ => None,
        };
    }
    if detail == "expected string key" {
        return help(if word(0) == "{" {
            "{ } needs if, for, while or fn before it"
        } else {
            r#"The keys of a Dict are text, e.g. {"1": "one"}"#
        });
    }
    if detail.contains("formatted string") {
        return raw
            .contains(':')
            .then(|| help(r#"For 2 decimals write f"{fixed(price, 2)}""#))
            .flatten();
    }
    if detail == "expected Array, got Dict" && word(0) == "for" {
        let end = spans.iter().skip(3).position(|w| w.1 == "{");
        let source = text(3, end.map_or(spans.len(), |i| i + 3)).unwrap_or("d");
        return Some(format!("Write for {} in keys({source}) {{ ... }}", word(1)));
    }
    if detail == "expected Array, got DataFrame" {
        return help(if word(0) == "for" {
            "Go through one column, e.g. for x in df.price { ... }"
        } else {
            "Give one column of the table, e.g. mean(df.price)"
        });
    }
    if detail == "expected Array, got Int" && word(0) == "for" {
        return help("Write for i in 0..3 { print(i) }");
    }
    if detail == "expected Array, got String" && word(0) == "for" {
        return help(r#"Write for c in split(text, "") { ... } for each character"#);
    }
    if detail == "expected the name of a column, got Int" {
        return help(r#"Write df["price"] for a column, head(df, 1) for the first row"#);
    }
    if detail.starts_with("expected number, got Array") && has(&["+"]) {
        return help("Add one item with items = push(items, value), numbers with vadd(a, b)");
    }
    if detail == "expected number, got String" && has(&["mutate"]) {
        return help(
            r#"The column holds text. Read it as numbers with read_csv_as(path, {"price": "Float64"})"#,
        );
    }
    if detail == "expected DataFrame, got Array" && pair("|>", "filter") {
        return help("For a list write items |> filter(fn(x) = x > 100), or filter(items, keep)");
    }
    if detail.starts_with("expected fn, got") {
        return help("Give a function, e.g. map(items, fn(x) = x * 2)");
    }
    if detail == "reduce expects 3 arguments" {
        return help("Say what to start with, e.g. reduce(items, 0, fn(sum, x) = sum + x)");
    }
    if let Some(rest) = detail.strip_prefix("match leaves out ") {
        let first = rest.split(", ").next().unwrap_or(rest);
        return Some(format!(
            "Add {first} {{ ... }}, or else {{ ... }} for all others"
        ));
    }
    if detail.ends_with(" is outside of this function, which cannot change it") {
        return help("Give the new value back, e.g. add = fn(n, x) = n + x and n = add(n, 1)");
    }
    if detail == "expected Array, got String" && has(&["map", "filter", "reduce", "sort_by"]) {
        return help(r#"Write split(text, "") for a list of the characters"#);
    }
    if detail == "expected comparison after filter column" {
        return help("Compare the column, e.g. df |> filter(price > 100)");
    }
    if detail.starts_with("expected number, got String") && has(&["*", "+", "-", "/"]) {
        return help(r#"Make a number of text with parse_int("12") or parse_float("1.5")"#);
    }
    if detail.starts_with("expected String, got") && has(&["+"]) {
        return help("Join text with str(value), or calculate with parse_int(text)");
    }
    if detail == "expected Int, got Float64" && matches!(word(1), "=" | "+=" | "-=" | "*=" | "/=") {
        return Some(format!(
            "Start with a decimal, e.g. var {} = 0.0, or keep whole numbers with int(x)",
            word(0)
        ));
    }
    if detail == "expected Float64, got Int" {
        return help("Write a decimal such as 5.0, or f64(x)");
    }
    if detail == "cannot index Tensor" {
        return help("Write tensor_at(x, [0, 0]) for one value, or flatten(x) for a list");
    }
    if detail.starts_with("unknown aggregation") {
        return help("Take the column for others, e.g. median(df.price)");
    }
    if detail.starts_with("expected ']', found 'for'") {
        return help(
            "Write map(items, fn(x) = x * 2), and filter(items, fn(x) = x > 1) for some of them",
        );
    }
    if let Some((_, name)) = detail
        .strip_suffix("' is immutable, declare with var")
        .and_then(|rest| rest.split_once('\''))
    {
        return Some(format!(
            "Write var {name} = ... where it gets its first value. A parameter needs a copy with another name"
        ));
    }
    if detail.starts_with("expected ']', found ':'") {
        return help("Write slice(items, 0, 2) for a part of a list");
    }
    let (line, block) = (
        detail.starts_with("expected newline"),
        detail.starts_with("expected '{', found "),
    );
    if !line && !block && !detail.starts_with("expected ')', found ") {
        return None;
    }
    if detail.ends_with("found '^'") {
        return help("Write pow(2, 3) for 2 * 2 * 2");
    }
    if has(&["in"]) && matches!(word(0), "if" | "while" | "}") && detail.ends_with("found 'in'") {
        return help(r#"Write contains(items, x), or has(d, "name") for a key of a Dict"#);
    }
    if has(&["lambda"]) {
        return help("Write a function without a name as fn(x) = x * 2");
    }
    if detail.ends_with("found 'if'") {
        return help("Write if with { }, e.g. if x > 0 { y = 1 } else { y = 2 }");
    }
    if detail.ends_with("found '='") && !block && !line {
        // The function around it.
        let at = spans.iter().position(|w| w.1 == "=").unwrap_or(0);
        let mut open = 0;
        let call = (1..at).rev().find(|&i| {
            open += i32::from(word(i) == "(") - i32::from(word(i) == ")");
            open > 0
        });
        return help(if call.is_some_and(|i| word(i - 1) == "print") {
            r#"print always ends the line. Join what belongs together, e.g. print(a + " " + b)"#
        } else {
            "Give only the values, in the order of the function, e.g. area(3, 4)"
        });
    }
    if has(&["summarize"]) && !line && !block {
        return help("Make the column first, e.g. df |> mutate(total = price * qty)");
    }
    if word(0) == "try" {
        return help("Write result = attempt(...), then if result.ok { print(result.value) }");
    }
    if detail
        .rsplit_once("found '")
        .is_some_and(|(_, x)| x.starts_with(['_', 'x', 'b']) && has(&["0", "1"]))
    {
        return help("Write numbers with digits only, e.g. 1000 or 0.5");
    }
    if line
        && spans
            .windows(3)
            .any(|w| w[0].1 == "return" && w[2].1 == ",")
    {
        return help("Return one value, e.g. a list with return [a, b]");
    }
    if line && word(1) == "," {
        return help("Give each name its own line, e.g. a = pair[0]");
    }
    if word(0) == "loop" {
        return help("Write while true { ... } and leave it with break");
    }
    if word(0) == "for" && detail.ends_with("found '..'") {
        return help("Steps are always 1. Multiply inside, e.g. for i in 0..5 { print(i * 2) }");
    }
    if has(&["and", "or", "not"]) {
        return help("Write && for and, || for or, ! for not");
    }
    if detail.ends_with("found ''") && raw.contains("//") {
        return help("// starts a comment. Whole numbers drop the fraction with /, e.g. 7 / 2");
    }
    if block && matches!(word(0), "if" | "while" | "for" | "fn" | "else" | "}") {
        return help(if detail.ends_with("found '='") {
            "Compare with ==, e.g. if x == 1 { print(x) }"
        } else {
            "Put the lines inside { and }, e.g. if x > 1 { print(x) }"
        });
    }
    // A call written as value.name(...).
    let method = (0..spans.len()).find(|&i| word(i + 1) == "." && word(i + 3) == "(");
    if let Some(i) = method {
        let (value, name) = (word(i), word(i + 2));
        return if name == "get" {
            help(r#"Write d["name"], and check first with has(d, "name")"#)
        } else if matches!(name, "append" | "push" | "add") {
            let item = text(i + 4, spans.len() - 1).unwrap_or("value");
            Some(format!("Write {value} = push({value}, {item})"))
        } else if matches!(name, "strip" | "length" | "size") {
            let name = if name == "strip" { "trim" } else { "len" };
            Some(format!("Write {name}({value}) with the value inside"))
        } else if FUNCTIONS.split(' ').any(|f| f == name) {
            Some(format!("Write {name}({value}) with the value inside"))
        } else {
            help("Write a function with the value inside, e.g. len(items)")
        };
    }
    if !line {
        return None;
    }
    let change = |i: usize| matches!(word(i), "=" | "+=" | "-=" | "*=" | "/=");
    match (word(0), word(1)) {
        ("def" | "function" | "func" | "fun", _) => {
            help("Start a function with fn, e.g. fn double(x) { return x * 2 }")
        }
        ("let" | "const" | "int" | "float", _) if change(2) => {
            help("Write total = 0, or var total = 0 if it changes later")
        }
        ("print", next) if next != "(" => help(r#"Write print("Hello") with ( and )"#),
        (_, ".") if change(3) => {
            help("Fields do not change. Make a new struct, or for a Dict write d[\"name\"] = 5")
        }
        _ => None,
    }
}
// Code and help for an error from a file operation (T401) or another program (T402).
// Also returns where the operation starts: a path after it may contain "line 9:".
fn outside(error: &str) -> Option<(&'static str, &'static str, usize)> {
    let mut rest = &error[error.find("line ")?..];
    while let Some(tail) = rest.strip_prefix("line ") {
        rest = tail.split_once(": ")?.1;
    }
    let start = error.len() - rest.len();
    let mut parts = rest.split(": ");
    let name = parts.next()?;
    parts.next()?;
    let ends = |why: &str| error.ends_with(&format!(": {why}"));
    if process::signature(name).is_some() {
        let hint = if ends("program not found") {
            "Check the spelling, or give the full path of the program"
        } else {
            ""
        };
        return Some(("T402", hint, start));
    }
    files::signature(name)?;
    let hint = if ends("already exists") {
        "Choose another name, or check first with if !exists(path) { ... }"
    } else if ends("no such file or folder") {
        "Check the path. Create a missing folder with make_dir(path)"
    } else if ends("is a folder") {
        "Give the path of a file. Use list_files(path) for the files in a folder"
    } else if ends("not a folder") {
        "Give the path of a folder, not a file"
    } else {
        ""
    };
    Some(("T401", hint, start))
}
pub fn issue(src: &str, error: &str, items: &Symbols) -> Issue {
    // A dependency already supplied its own location. A quick fix must
    // never replace text in the importing document.
    if error.contains("\n  ") {
        return Issue {
            code: "T301",
            line: 0,
            byte_start: 0,
            start: 0,
            end: 0,
            message: error.into(),
            replacement: None,
        };
    }
    // Paths and program names may hold any words, so look at the operation first.
    let outside = outside(error);
    let places = &error[..outside.map_or(error.len(), |o| o.2)];
    let mut line = 0;
    for fragment in places.split("line ").skip(1) {
        if let Some((n, _)) = fragment.split_once(':')
            && let Ok(n) = n.parse::<usize>()
        {
            line = n.saturating_sub(1)
        }
    }
    line = line.min(src.lines().count().saturating_sub(1));
    let raw = src.lines().nth(line).unwrap_or("");
    let mut start = raw.len() - raw.trim_start().len();
    let mut end = raw.trim_end().len().max(start);
    let detail = error.rsplit_once(": ").map_or(error, |(_, tail)| tail);
    let code = if let Some((code, ..)) = outside {
        code
    } else if detail.starts_with("unknown variable") {
        "T101"
    } else if detail.starts_with("unknown function") {
        "T102"
    } else if detail.contains("immutable") {
        "T103"
    } else if detail.contains("formatted string") {
        "T104"
    } else if detail.contains("bounds") {
        "T201"
    } else if detail.contains("division by zero") {
        "T202"
    } else if detail.contains("overflow") {
        "T203"
    } else if detail.starts_with("expected ") {
        "T110"
    } else {
        "T100"
    };
    let mut message = error.to_string();
    let mut replacement = None;
    let habit = if outside.is_none() {
        habit(raw, detail)
    } else {
        None
    };
    for (prefix, kind) in [("unknown function '", 3), ("unknown variable '", 6)] {
        if let Some((_, rest)) = error.split_once(prefix)
            && let Some((word, _)) = rest.split_once('\'')
            && let Ok(tokens) = lex(raw)
            && let Ok(spans) = fmt::spans(raw, &tokens[..tokens.len() - 1])
            && let Some(pos) = occurrence(&spans, word)
        {
            start = pos;
            end = start + word.len();
            if word.len() <= 128 && habit.is_none() {
                // Every one-letter name is one step from every other, so none is a likely typo.
                let limit = match word.chars().count() {
                    0..=1 => 0,
                    2..=3 => 1,
                    _ => 2,
                };
                let mut candidates = items
                    .iter()
                    .filter(|(s, sym)| {
                        (sym.kind == kind || sym.kind == 20) && s.len() <= 128 && s.as_str() != word
                    })
                    .map(|(s, _)| (distance(word, s), s))
                    .filter(|(d, _)| *d <= limit)
                    .collect::<Vec<_>>();
                candidates.sort_unstable();
                if let Some(&(d, best)) = candidates.first()
                    && candidates.get(1).is_none_or(|other| other.0 != d)
                {
                    message.push_str(&format!(" — did you mean '{best}'?"));
                    replacement = Some(best.clone());
                }
            }
        }
    }
    if replacement.is_none() {
        let mut usage;
        let missing = detail
            .strip_prefix("unknown variable '")
            .and_then(|rest| rest.strip_suffix('\''));
        let hint = if let Some((_, hint, _)) = outside {
            hint
        } else if let Some(hint) = &habit {
            hint
        } else if let Some(name) = detail
            .split_once(" expects ")
            .filter(|(_, rest)| rest.ends_with(" arguments"))
            .map(|x| x.0)
        {
            let own = items.get(name).filter(|x| x.def.is_some());
            usage = match own {
                Some(own) => own.detail.trim_start_matches("fn ").to_owned(),
                None => info(name),
            };
            if usage.ends_with("(...)") {
                ""
            } else {
                usage.insert_str(0, "Write ");
                &usage
            }
        } else if detail.contains("formatted string") {
            r#"Use f"Hi {name}" with a value inside. Write {{ and }} for literal braces"#
        } else if detail == "already exists" {
            if raw.contains("write_csv") {
                "Choose another name, or replace the file with overwrite_csv(df, path)"
            } else if raw.contains("save") {
                "Choose another name, or replace the file with overwrite_model(model, path)"
            } else {
                "Choose another name, or replace the file with overwrite_text(path, text)"
            }
        } else if detail == "no such file or folder" {
            "Check the path. It starts at the folder where you run tai"
        } else if detail == "invalid escape" {
            r#"Use \\ for a backslash or \n for a new line"#
        } else if detail.starts_with("slice out of bounds") {
            "Keep 0 <= start && start <= end && end <= len(items)"
        } else if detail.contains(" expects a number, got String") {
            r#"Convert text first, e.g. parse_int("12") or parse_float("1.5")"#
        } else if matches!(
            detail,
            "invalid arguments to set_at" | "invalid arguments to put"
        ) {
            r#"For an Array write xs[0] = 5 with a whole number, for a Dict d["name"] = 5 with text"#
        } else if detail.starts_with("missing key ") {
            r#"Check first, e.g. if has(d, "name") { print(d["name"]) }"#
        } else if detail.contains("bounds") {
            "Check 0 <= i && i < len(items) before reading items[i]"
        } else if detail.contains("overflow") || detail.contains("integer out of range") {
            "Keep each Int operation within -9223372036854775808 to 9223372036854775807"
        } else if detail.contains("expected newline") {
            "Put each statement on its own line"
        } else if detail.starts_with("expected 'else if'") {
            r#"Write else if, e.g. if x > 1 { print("big") } else if x > 0 { print("small") }"#
        } else if detail.starts_with("expected a value after '+'") {
            "To add one, write x += 1"
        } else if detail == "expected identifier" {
            "Use a name like total, starting with a letter or _"
        } else if detail.starts_with("expected Int") {
            "Use a whole number, e.g. count: Int = 3"
        } else if detail == "expected String, got Secret" {
            "Show the text with reveal(value) where nobody else sees it"
        } else if detail.starts_with("expected String") {
            "Convert the value with str(value)"
        } else if detail.contains("call depth") {
            "Add a stopping condition or replace recursion with a loop"
        } else if let Some(name) = missing.filter(|name| {
            FUNCTIONS.split(' ').any(|f| f == *name)
                || items.get(*name).is_some_and(|x| x.kind == 3)
        }) {
            usage = format!("{name} is a function, so write {name}(...)");
            &usage
        } else if let Some(name) = missing.filter(|name| outer(src, line, name)) {
            usage =
                format!("A function sees only its parameters, so give it {name} as one of them");
            &usage
        } else if detail.starts_with("unknown variable '") {
            "Define the name before using it, e.g. total = 0"
        } else if detail.starts_with("unknown function '") {
            "Check the spelling or define a function first, e.g. fn double(x) = x * 2"
        } else if detail.contains("is immutable") {
            "Use var at the original declaration, e.g. var total = 0"
        } else if detail.starts_with("expected Bool") {
            "Use true, false or a comparison, e.g. if count > 0 { print(count) }"
        } else if detail == "division by zero" {
            "Check the divisor first, e.g. if n != 0 { print(total / n) }"
        } else if detail == "unclosed string" {
            r#"Close the text with a double quote, e.g. print("Hello")"#
        } else if detail.starts_with("expected ')'") {
            "Close the expression with )"
        } else if detail.starts_with("expected '}'") {
            "Close the block with }"
        } else if detail.starts_with("expected ']'") {
            "Close the list or index with ]"
        } else {
            ""
        };
        if !hint.is_empty() {
            message.push_str(" — help: ");
            message.push_str(hint);
        }
        if detail.starts_with("expected '") && detail.ends_with("found ''") {
            start = end;
        }
    }
    Issue {
        code,
        byte_start: start,
        line,
        start: raw[..start].encode_utf16().count(),
        end: raw[..end].encode_utf16().count(),
        message,
        replacement,
    }
}
pub fn explain(file: &str, error: String) -> String {
    if !error.contains("line ") || error.contains("\n  ") {
        return error;
    }
    let Ok(src) = std::fs::read_to_string(file) else {
        return error;
    };
    render(&src, error)
}
pub fn render(src: &str, error: String) -> String {
    if !error.contains("line ") || error.contains("\n  ") {
        return error;
    }
    let src = unmarked(src);
    let named = ["unknown variable '", "unknown function '", " expects "];
    let items = if named.iter().any(|x| error.contains(x)) {
        symbols(src)
    } else {
        Symbols::new()
    };
    let d = issue(src, &error, &items);
    let raw = src.lines().nth(d.line).unwrap_or("");
    let prefix = raw[..d.byte_start].replace('\t', "    ");
    let shown = raw.replace('\t', "    ");
    format!(
        "{} [{}]\n  {} | {}\n  {} | {}^",
        d.message,
        d.code,
        d.line + 1,
        shown,
        " ".repeat((d.line + 1).to_string().len()),
        " ".repeat(unicode_width::UnicodeWidthStr::width(prefix.as_str()))
    )
}
