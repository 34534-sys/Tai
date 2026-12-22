use super::*;
use std::collections::BTreeMap;

pub struct Symbol {
    pub detail: String,
    pub kind: u8,
    pub def: Option<(usize, usize)>,
}
pub type Symbols = BTreeMap<String, Symbol>;
const FUNCTIONS: &str = "app_data_dir window window_test db_open db_execute db_many db_frame db_query db_begin db_commit db_rollback db_close element component html_page html_response css_response form_decode serve serve_n json_response text_response dense sequential train sigmoid softmax tanh save load accuracy print len has put push set_at csv_rows parallel_map assert assert_eq read_async await_text args read_text trim upper lower write_text split join contains parse_int parse_float str json_encode json_decode csv_decode csv_encode attempt fail mean median sd variance summary zscore quantile cor lm predict column inner_join left_join semi_join anti_join is_na na drop_na fill_na read_csv_as write_csv mutate scan_csv scan_csv_as read_csv dataframe nrow ncol names select summarize group_by arrange head filter";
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
        "flatten" => "flatten(tensor) -> Array<Float64>",
        "relu" => "relu(tensor) -> Tensor",
        "transpose" => "transpose(tensor) -> Tensor (swap last two axes)",
        "filter" => "df |> filter(price > 100)",
        "select" => "df |> select(category, price)",
        "mutate" => "df |> mutate(total = price * qty)",
        "group_by" => "df |> group_by(region, category)",
        "summarize" => "df |> summarize(total = sum(price), orders = count())",
        "arrange" => "df |> arrange(price)",
        "fill_na" => "df |> fill_na(price, 0)",
        "drop_na" => "df |> drop_na(price)",
        "print" => "print(values...) -> Unit",
        "app_data_dir" => "app_data_dir(name: String) -> String",
        "window" => "window(config: Dict, handler) -> Dict",
        "window_test" => "window_test(config: Dict, events: Array, handler) -> Dict",
        "db_open" => "db_open(path: String) -> Database",
        "db_execute" => "db_execute(db: Database, sql: String, params: Array) -> Int",
        "db_many" => "db_many(db: Database, sql: String, rows: Array<Array>) -> Int",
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
        "dense" => "dense(inputs, outputs) -> Layer",
        "sequential" => "sequential([dense(2, 8), relu(), dense(8, 1)]) -> Model",
        "load" => "load(path) -> Model",
        "save" => "save(model, path) -> Unit",
        "accuracy" => "accuracy(predictions, targets) -> Float64",
        "quantile" => "quantile(values, probability) -> Float64",
        n if frame::is_join(n) => return format!("left |> {n}(right, key)"),
        _ => {
            if let Some((args, out)) = data::signature(name)
                .or_else(|| frame::signature(name))
                .or_else(|| stats::signature(name))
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
    for name in "fn return if else while for in var struct import use true false Int Bool String Array Dict Unit Model Layer Tensor Matrix Float32 Float64 ReadTask Database DataFrame CsvScan Missing".split_whitespace(){
        out.insert(name.into(),Symbol{detail:name.into(),kind:14,def:None});
    }
    for (line, raw) in src.lines().enumerate() {
        let Ok(tokens) = lex(raw) else { continue };
        let Ok(parts) = fmt::spans(raw, &tokens[..tokens.len() - 1]) else {
            continue;
        };
        let (i, kind) = match parts.as_slice() {
            [(_, "fn"), _, ..] => (1, 3),
            [(_, "struct"), _, ..] => (1, 22),
            [(_, "var" | "for"), _, ..] => (1, 6),
            [(_, name), (_, "=" | ":"), ..]
                if name.starts_with(|c: char| c.is_alphabetic() || c == '_') =>
            {
                (0, 6)
            }
            _ => continue,
        };
        let (offset, name) = parts[i];
        if !name.starts_with(|c: char| c.is_alphabetic() || c == '_') {
            continue;
        }
        let detail = raw
            .split(['{', '=', '#'])
            .next()
            .unwrap_or("")
            .trim()
            .to_owned();
        let def = Some((line, raw[..offset].encode_utf16().count()));
        out.insert(name.to_owned(), Symbol { kind, detail, def });
    }
    out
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
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub message: String,
    pub replacement: Option<String>,
}
pub fn issue(src: &str, error: &str, items: &Symbols) -> Issue {
    let mut line = 0;
    for fragment in error.split("line ").skip(1) {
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
    let mut message = error.to_string();
    let mut replacement = None;
    for (prefix, kind) in [("unknown function '", 3), ("unknown variable '", 6)] {
        if let Some((_, rest)) = error.split_once(prefix)
            && let Some((word, _)) = rest.split_once('\'')
            && let Ok(tokens) = lex(raw)
            && let Ok(spans) = fmt::spans(raw, &tokens[..tokens.len() - 1])
            && let Some(&(pos, _)) = spans.iter().find(|(_, s)| *s == word)
        {
            start = pos;
            end = start + word.len();
            if word.len() <= 128 {
                let limit = if word.chars().count() <= 3 { 1 } else { 2 };
                if let Some((_, best)) = items
                    .iter()
                    .filter(|(s, sym)| sym.kind == kind && s.len() <= 128 && s.as_str() != word)
                    .map(|(s, _)| (distance(word, s), s))
                    .filter(|(d, _)| *d <= limit)
                    .min()
                {
                    message.push_str(&format!(" — did you mean '{best}'?"));
                    replacement = Some(best.clone());
                }
            }
        }
    }
    if replacement.is_none() {
        let detail = error.rsplit_once(": ").map_or(error, |(_, tail)| tail);
        let hint = if detail.starts_with("unknown variable '") {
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
        line,
        start: raw[..start].encode_utf16().count(),
        end: raw[..end].encode_utf16().count(),
        message,
        replacement,
    }
}
pub fn explain(file: &str, error: String) -> String {
    let Ok(src) = std::fs::read_to_string(file) else {
        return error;
    };
    render(&src, error)
}
pub fn render(src: &str, error: String) -> String {
    if !error.contains("line ") {
        return error;
    }
    let d = issue(src, &error, &symbols(src));
    let raw = src.lines().nth(d.line).unwrap_or("");
    format!(
        "{}\n  {} | {}\n  {} | {}^",
        d.message,
        d.line + 1,
        raw,
        " ".repeat((d.line + 1).to_string().len()),
        " ".repeat(d.start)
    )
}
