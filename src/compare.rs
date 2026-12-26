// tai compare: run several programs in turn, measure each one, and point out
// which are worth keeping. Choosing takes numbers only, so tests need no clock.
use super::*;
use measure::Usage;
use std::{
    cmp::Ordering,
    io::Read,
    process::{Command, ExitStatus},
};
use unicode_width::UnicodeWidthStr;

const USAGE: &str =
    "usage: tai compare FILE.tai FILE.tai... [--min-score N] [--runs N] [-- ARGS...]";
// Differences below these, or within 5%, are noise.
const TIME: f64 = 5.;
const CPU: f64 = 20.;
const MEMORY: f64 = 1e6;

#[derive(Debug, PartialEq)]
struct Options {
    files: Vec<String>,
    min: Option<f64>,
    runs: usize,
    args: Vec<String>,
}
fn options(args: &[String]) -> R<Options> {
    let mut o = Options {
        files: vec![],
        min: None,
        runs: 5,
        args: vec![],
    };
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--" => {
                o.args = args.cloned().collect();
                break;
            }
            "--min-score" => {
                let n = args.next().and_then(|s| s.parse::<f64>().ok());
                o.min = Some(
                    n.filter(|n| n.is_finite())
                        .ok_or("--min-score needs a number")?,
                )
            }
            "--runs" => {
                let n = args.next().and_then(|s| s.parse().ok());
                o.runs = n
                    .filter(|&n| n > 0)
                    .ok_or("--runs needs a whole number from 1")?
            }
            _ if a.starts_with('-') => return Err(format!("unknown option {a}\n{USAGE}")),
            _ => o.files.push(a.clone()),
        }
    }
    if o.files.len() < 2 {
        return Err(format!("compare needs at least 2 files\n{USAGE}"));
    }
    Ok(o)
}

type Score = Option<Result<f64, String>>;
/// The last `score: NUMBER` line. Keeps one short line at a time, whatever the program prints.
fn read_score(mut from: impl Read) -> Score {
    const LONGEST: usize = 1024;
    fn parse(line: &[u8], cut: bool) -> Score {
        let line = String::from_utf8_lossy(line);
        let line = line.trim();
        let n = line.strip_prefix("score:")?.trim().parse::<f64>().ok();
        Some(
            n.filter(|n| n.is_finite() && !cut)
                .ok_or_else(|| line.chars().take(80).collect()),
        )
    }
    let (mut found, mut line, mut cut) = (None, Vec::new(), false);
    let mut bytes = [0; 8192];
    loop {
        let n = match from.read(&mut bytes) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        for &b in &bytes[..n] {
            if b == b'\n' {
                found = parse(&line, cut).or(found);
                line.clear();
                cut = false;
            } else if line.len() < LONGEST {
                line.push(b)
            } else {
                cut = true
            }
        }
    }
    parse(&line, cut).or(found)
}
/// The end of an error report, at most 64 KB.
fn read_tail(mut from: impl Read) -> String {
    const KEEP: usize = 64 << 10;
    let mut tail = Vec::new();
    let mut bytes = [0; 8192];
    loop {
        match from.read(&mut bytes) {
            Ok(0) => break,
            Ok(n) => {
                tail.extend_from_slice(&bytes[..n]);
                if tail.len() > 2 * KEEP {
                    tail.drain(..tail.len() - KEEP);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    let start = tail.len().saturating_sub(KEEP);
    String::from_utf8_lossy(&tail[start..])
        .trim_end()
        .to_string()
}

#[derive(Default)]
struct Entry {
    name: String,
    runs: Vec<(Usage, Option<f64>)>,
    // Why it is out, and what it printed to stderr.
    failure: Option<(String, String)>,
}
fn exit(status: ExitStatus) -> String {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return format!("stopped by signal {signal}");
    }
    format!("failed with exit code {}", status.code().unwrap_or(-1))
}
impl Entry {
    fn run(&mut self, exe: &std::path::Path, args: &[String], warmup: bool) -> R<Option<f64>> {
        let mut command = Command::new(exe);
        command.arg("run").arg(&self.name).arg("--").args(args);
        let done = measure::run(&mut command, read_score, read_tail)
            .map_err(|e| format!("{}: {e}", self.name))?;
        let score = match (done.status.success(), done.out) {
            (false, _) => {
                self.failure = Some((exit(done.status), done.err));
                return Ok(None);
            }
            (_, Some(Err(line))) => {
                self.failure = Some((format!("not a score: {line}"), String::new()));
                return Ok(None);
            }
            (_, score) => score.and_then(Result::ok),
        };
        if !warmup {
            self.runs.push((done.usage, score))
        }
        Ok(score)
    }
    fn fail(&mut self, reason: impl Into<String>) {
        self.failure = Some((reason.into(), String::new()))
    }
    fn row(&self) -> Option<Row> {
        let of = |f: fn(&Usage) -> f64| {
            let mut v: Vec<_> = self.runs.iter().map(|(u, _)| f(u)).collect();
            v.sort_by(f64::total_cmp);
            v
        };
        let (time, cpu, memory) = (of(|u| u.time), of(|u| u.cpu), of(|u| u.memory));
        let n = time.len();
        let mut scores: Vec<_> = self.runs.iter().filter_map(|r| r.1).collect();
        scores.sort_by(f64::total_cmp);
        Some(Row {
            name: self.name.clone(),
            time: median(&time)?,
            cpu: median(&cpu)?,
            memory: *memory.last()?,
            score: scores.first().copied().zip(scores.last().copied()),
            spread: time[(3 * n / 4).min(n - 1)] - time[n / 4],
        })
    }
}
fn median(sorted: &[f64]) -> Option<f64> {
    let n = sorted.len();
    Some((sorted.get(n / 2)? + sorted[(n - 1) / 2]) / 2.)
}

#[derive(Clone, Debug)]
struct Row {
    name: String,
    time: f64,
    cpu: f64,
    memory: f64,
    // Lowest and highest. Choosing uses the lowest.
    score: Option<(f64, f64)>,
    // Between the quartiles of time.
    spread: f64,
}
fn same(a: f64, b: f64, noise: f64) -> bool {
    (a - b).abs() < noise || a.max(b) <= a.min(b) * 1.05
}
impl Row {
    fn costs(&self) -> [(f64, f64); 3] {
        [(self.time, TIME), (self.memory, MEMORY), (self.cpu, CPU)]
    }
    fn weight(&self) -> f64 {
        self.costs()
            .iter()
            .map(|&(x, noise)| x.max(noise))
            .product()
    }
    fn lowest(&self) -> f64 {
        self.score.map_or(0., |s| s.0)
    }
    fn beats(&self, other: &Self) -> bool {
        let mut better = self.lowest() > other.lowest();
        for ((a, noise), (b, _)) in self.costs().into_iter().zip(other.costs()) {
            if !same(a, b, noise) {
                if a > b {
                    return false;
                }
                better = true
            }
        }
        better && self.lowest() >= other.lowest()
    }
}
/// What to say about each row, in the order given. `Err` holds the row that beats it.
fn choose(rows: &[Row]) -> Vec<Result<String, usize>> {
    // Comparing only with rows already kept means "within 5%" can never go round in a
    // circle and remove everything.
    let mut order: Vec<_> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        rows[a]
            .weight()
            .total_cmp(&rows[b].weight())
            .then_with(|| rows[a].name.cmp(&rows[b].name))
    });
    let mut kept: Vec<usize> = vec![];
    let mut out: Vec<_> = rows.iter().map(|_| Ok(String::new())).collect();
    for i in order {
        match kept.iter().find(|&&k| rows[k].beats(&rows[i])) {
            Some(&k) => out[i] = Err(k),
            None => kept.push(i),
        }
    }
    if let [only] = kept[..] {
        out[only] = Ok("best".into());
        return out;
    }
    let least = |f: fn(&Row) -> f64| kept.iter().map(|&i| f(&rows[i])).fold(f64::MAX, f64::min);
    let (time, memory, cpu) = (least(|r| r.time), least(|r| r.memory), least(|r| r.cpu));
    let score = -least(|r| -r.lowest());
    let scores_differ = kept.iter().any(|&i| rows[i].lowest() < score);
    for &i in &kept {
        let r = &rows[i];
        let labels: Vec<_> = [
            (same(r.time, time, TIME), "fastest"),
            (same(r.memory, memory, MEMORY), "least memory"),
            (scores_differ && r.lowest() == score, "highest score"),
            (same(r.cpu, cpu, CPU), "least cpu"),
        ]
        .into_iter()
        .filter_map(|(yes, label)| yes.then_some(label))
        .collect();
        out[i] = Ok(if labels.is_empty() {
            "in between".into()
        } else {
            // Least CPU matters only when nothing else explains the row.
            let n = labels.len();
            let shown = if n > 1 && labels[n - 1] == "least cpu" {
                n - 1
            } else {
                n
            };
            labels[..shown].join(", ")
        })
    }
    out
}

fn duration(ms: f64) -> String {
    if ms < 1000. {
        format!("{ms:.1} ms")
    } else {
        format!("{:.2} s", ms / 1000.)
    }
}
fn number(x: f64) -> String {
    let s = format!("{x:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
fn range((low, high): (f64, f64)) -> String {
    let (low, high) = (number(low), number(high));
    if low == high {
        low
    } else {
        format!("{low} to {high}")
    }
}
fn table(lines: &[[String; 6]]) -> String {
    let width: Vec<_> = (0..5)
        .map(|c| lines.iter().map(|l| l[c].width()).max().unwrap_or(0))
        .collect();
    let mut out = String::new();
    for line in lines {
        let mut text = String::new();
        for (c, cell) in line.iter().enumerate() {
            let pad = " ".repeat(width.get(c).map_or(0, |w| w - cell.width()));
            // Names line up on the left, numbers on the right.
            text += &if c == 0 || c == 5 {
                format!("{cell}{pad}   ")
            } else {
                format!("{pad}{cell}   ")
            };
        }
        out += text.trim_end();
        out.push('\n');
    }
    out
}
fn report(entries: &[Entry], o: &Options, external: bool) -> String {
    let rows: Vec<_> = entries
        .iter()
        .filter(|e| e.failure.is_none())
        .filter_map(Entry::row)
        .collect();
    let verdicts = choose(&rows);
    let mut order: Vec<_> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        let by = |i: usize| (verdicts[i].is_err(), rows[i].time);
        by(a)
            .partial_cmp(&by(b))
            .unwrap_or(Ordering::Equal)
            .then_with(|| rows[a].name.cmp(&rows[b].name))
    });
    let cells = |name: &str, r: Option<&Row>, note: String| {
        let show = |f: fn(&Row) -> String| r.map_or("-".into(), f);
        [
            name.into(),
            show(|r| duration(r.time)),
            show(|r| format!("{:.1} MB", r.memory / 1e6)),
            show(|r| duration(r.cpu)),
            show(|r| r.score.map_or("-".into(), range)),
            note,
        ]
    };
    let mut lines = vec![["pipeline", "time", "memory", "cpu", "score", ""].map(String::from)];
    for &i in &order {
        let note = match &verdicts[i] {
            Ok(label) => label.clone(),
            Err(k) => format!("beaten by {}", rows[*k].name),
        };
        lines.push(cells(&rows[i].name, Some(&rows[i]), note));
    }
    for e in entries {
        if let Some((reason, _)) = &e.failure {
            lines.push(cells(&e.name, e.row().as_ref(), reason.clone()))
        }
    }
    let s = if o.runs == 1 { "" } else { "s" };
    let mut out = table(&lines);
    out += &format!("\n{} run{s} each after 1 warmup\n", o.runs);
    let kept: Vec<_> = order.iter().filter(|&&i| verdicts[i].is_ok()).collect();
    if let Some(&&fast) = kept.first()
        && let Some(&&small) = kept
            .iter()
            .min_by(|a, b| rows[***a].memory.total_cmp(&rows[***b].memory))
    {
        let (f, m) = (&rows[fast], &rows[small]);
        if !same(f.time, m.time, TIME) && !same(f.memory, m.memory, MEMORY) {
            out += &format!(
                "{} is {:.1}x as fast as {} but uses {:.1}x the memory\n",
                f.name,
                m.time / f.time,
                m.name,
                f.memory / m.memory
            )
        }
    }
    if !rows.is_empty() && rows.iter().all(|r| r.score.is_none()) {
        out += "note: no program printed a score, so quality was not compared\n"
    }
    if o.runs < 3 {
        out += "note: fewer than 3 runs cannot show how much the time varies\n"
    }
    for r in &rows {
        if r.spread >= TIME && r.spread > r.time * 0.1 {
            out += &format!("note: the time of {} varies, try more --runs\n", r.name)
        }
    }
    if external {
        out += if cfg!(windows) {
            "note: programs started by run or run_live are not measured\n"
        } else {
            "note: memory is the largest single program, not the sum of programs started by run or run_live\n"
        }
    }
    out
}
fn check_scores(entries: &mut [Entry], scores: &[Option<f64>], o: &Options) -> R<()> {
    let running = |e: &Entry| e.failure.is_none();
    let missing: Vec<_> = (0..entries.len())
        .filter(|&i| running(&entries[i]) && scores[i].is_none())
        .collect();
    if o.min.is_some() {
        for i in missing {
            entries[i].fail("no score")
        }
    } else if let Some(&i) = missing.first()
        && scores.iter().any(Option::is_some)
    {
        return Err(format!(
            "{} prints no score but others do: print(\"score:\", value) in every file or in none",
            entries[i].name
        ));
    }
    Ok(())
}
pub fn command(args: &[String]) -> R<()> {
    let o = options(args)?;
    let mut paths = vec![];
    let mut external = false;
    // Find every mistake before anything runs.
    for f in &o.files {
        let block = modules::load(f).map_err(|e| editor::explain(f, e))?;
        // A program may define its own function with either name.
        external |= ["run", "run_live"].iter().any(|n| {
            compiler::calls(&block, &[n])
                && !block
                    .iter()
                    .any(|(_, s)| matches!(s, Stmt::Def(own, _) if own == n))
        });
        let path = std::fs::canonicalize(f).map_err(|e| format!("{f}: {}", reason(&e)))?;
        if paths.contains(&path) {
            return Err(format!("{f} is listed twice"));
        }
        paths.push(path)
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut entries: Vec<_> = o
        .files
        .iter()
        .map(|f| Entry {
            name: f.clone(),
            ..Entry::default()
        })
        .collect();
    let n = entries.len();
    for round in 0..=o.runs {
        let mut scores = vec![None; n];
        // Start with a different file each round, so none always goes first.
        for i in (0..n).map(|k| (k + round) % n) {
            if entries[i].failure.is_some() {
                continue;
            }
            if round == 0 {
                eprintln!("warmup: {}", entries[i].name)
            } else {
                eprintln!("run {round}/{}: {}", o.runs, entries[i].name)
            }
            scores[i] = entries[i].run(&exe, &o.args, round == 0)?;
        }
        check_scores(&mut entries, &scores, &o)?;
    }
    if let Some(min) = o.min {
        for e in &mut entries {
            if e.failure.is_none()
                && let Some((low, _)) = e.row().and_then(|r| r.score)
                && low < min
            {
                e.fail(format!("score {low} is below {min}"))
            }
        }
    }
    for e in &entries {
        if let Some((_, text)) = &e.failure
            && !text.is_empty()
        {
            eprintln!("\n{}:\n{text}", e.name)
        }
    }
    eprintln!();
    print!("{}", report(&entries, &o, external));
    if entries.iter().all(|e| e.failure.is_some()) {
        return Err("no program passed".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(name: &str, time: f64, memory: f64, cpu: f64, score: Option<f64>) -> Row {
        Row {
            name: name.into(),
            time,
            cpu,
            memory: memory * 1e6,
            score: score.map(|s| (s, s)),
            spread: 0.,
        }
    }
    // Verdicts by name, checked to be the same in every order of the files.
    fn verdicts(rows: &[Row]) -> Vec<(String, String)> {
        let read = |rows: &[Row]| {
            let mut v: Vec<_> = choose(rows)
                .into_iter()
                .zip(rows)
                .map(|(v, r)| {
                    (
                        r.name.clone(),
                        v.unwrap_or_else(|k| format!("< {}", rows[k].name)),
                    )
                })
                .collect();
            v.sort();
            v
        };
        let first = read(rows);
        let mut rows = rows.to_vec();
        for _ in 0..rows.len() {
            rows.rotate_left(1);
            assert_eq!(read(&rows), first);
            let mut back = rows.clone();
            back.reverse();
            assert_eq!(read(&back), first);
        }
        first
    }
    fn expect(rows: &[Row], wanted: &[(&str, &str)]) {
        let wanted: Vec<_> = wanted
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        assert_eq!(verdicts(rows), wanted)
    }
    #[test]
    fn one_winner_beats_the_rest() {
        expect(
            &[
                row("a", 100., 10., 100., None),
                row("b", 200., 20., 200., None),
                row("c", 100., 30., 100., None),
            ],
            &[("a", "best"), ("b", "< a"), ("c", "< a")],
        );
    }
    #[test]
    fn a_trade_keeps_both_sides() {
        expect(
            &[
                row("batch", 700., 140., 1900., Some(0.93)),
                row("small", 1200., 80., 1100., Some(0.91)),
                row("full", 2900., 410., 7800., Some(0.93)),
            ],
            &[
                ("batch", "fastest, highest score"),
                ("full", "< batch"),
                ("small", "least memory"),
            ],
        );
    }
    #[test]
    fn a_better_score_is_never_removed() {
        expect(
            &[
                row("good", 900., 90., 900., Some(0.99)),
                row("quick", 100., 10., 100., Some(0.5)),
            ],
            &[
                ("good", "highest score"),
                ("quick", "fastest, least memory"),
            ],
        );
    }
    #[test]
    fn small_differences_are_ties() {
        expect(
            &[
                row("a", 100., 10., 100., None),
                row("b", 104., 10.4, 104., None),
            ],
            &[
                ("a", "fastest, least memory"),
                ("b", "fastest, least memory"),
            ],
        );
        // Below the noise floor even large ratios mean nothing.
        expect(
            &[row("a", 2., 2.5, 1., None), row("b", 6., 3.4, 15., None)],
            &[
                ("a", "fastest, least memory"),
                ("b", "fastest, least memory"),
            ],
        );
        // The same cost, but a better score decides.
        expect(
            &[
                row("a", 100., 10., 100., Some(0.8)),
                row("b", 104., 10.4, 104., Some(0.9)),
            ],
            &[
                ("a", "fastest, least memory"),
                ("b", "fastest, least memory, highest score"),
            ],
        );
    }
    #[test]
    fn a_circle_of_near_ties_keeps_someone() {
        // Each is within 5% of the next on two costs and clearly better on one.
        let rows = [
            row("a", 1000., 104., 1080., None),
            row("b", 1040., 108., 1000., None),
            row("c", 1080., 100., 1040., None),
        ];
        assert!(rows[1].beats(&rows[0]) && rows[2].beats(&rows[1]) && rows[0].beats(&rows[2]));
        let v = verdicts(&rows);
        assert!(v.iter().any(|(_, v)| !v.starts_with('<')), "{v:?}");
    }
    #[test]
    fn scores_are_read_from_the_last_line() {
        let read = |s: &str| read_score(s.as_bytes());
        assert_eq!(read(""), None);
        assert_eq!(read("my score: 3\nscored: 4\n"), None);
        assert_eq!(read("score: 0.5\nscore: 0.75\r\ndone\n"), Some(Ok(0.75)));
        assert_eq!(read("score: -2"), Some(Ok(-2.)));
        for bad in [
            "score: NaN",
            "score: inf",
            "score: ดี",
            "score:",
            "score: 1 2",
        ] {
            assert_eq!(read(bad), Some(Err(bad.into())));
        }
        // A cut line must not become a different number.
        let long = format!("score: {}", "1".repeat(5000));
        assert!(matches!(read(&long), Some(Err(_))));
        assert_eq!(
            read(&format!("{}\nscore: 1\n", "x".repeat(5_000_000))),
            Some(Ok(1.))
        );
    }
    #[test]
    fn the_tail_is_short() {
        let text = format!("{}end\n", "x".repeat(5_000_000));
        let tail = read_tail(text.as_bytes());
        assert!(tail.len() < 64 << 10 && tail.ends_with("xend"));
        assert_eq!(read_tail(&b"short\n"[..]), "short");
    }
    #[test]
    fn option_mistakes() {
        let parse = |s: &str| options(&s.split_whitespace().map(String::from).collect::<Vec<_>>());
        assert_eq!(
            parse("a.tai --runs 3 b.tai --min-score -0.5 -- --runs x"),
            Ok(Options {
                files: vec!["a.tai".into(), "b.tai".into()],
                min: Some(-0.5),
                runs: 3,
                args: vec!["--runs".into(), "x".into()],
            })
        );
        for bad in [
            "",
            "a.tai",
            "a.tai -- b.tai",
            "a.tai b.tai --runs",
            "a.tai b.tai --runs 0",
            "a.tai b.tai --runs 1.5",
            "a.tai b.tai --min-score NaN",
            "a.tai b.tai --min-score inf",
            "a.tai b.tai --fast",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn numbers_and_columns() {
        assert_eq!(range((0.9, 0.9)), "0.9");
        assert_eq!(range((-1., 0.12345)), "-1 to 0.1235");
        let line = |a: &str, b: &str| [a, b, "", "", "", "x"].map(String::from);
        // The marks above and below Thai letters take no room.
        let out = table(&[line("ที่นี่", "1"), line("abcd", "22")]);
        let ends: Vec<_> = out.lines().map(UnicodeWidthStr::width).collect();
        assert_eq!(ends[0], ends[1], "{out}");
    }
}
