// Charts as SVG. `chart` makes a node for `html_page` and a window, and `svg` its text. A node
// keeps the data, not text, and becomes SVG only here, so data cannot bring in HTML of its own.
// Shared by the interpreter and native programs.
use super::{Buffer, Direct, Fields, R, Rc, Value};
use Value::{Dict, String as Text};
use std::fmt::Write as _;
/// The tag of a node with a chart.
pub const TAG: &str = "chart";
pub const NAMES: [&str; 6] = ["kind", "x", "y", "title", "x_title", "y_title"];
pub fn signature(n: &str) -> Option<(&'static [&'static str], &'static str)> {
    Some(match n {
        "chart" => (&["String", "", "", "String", "String", "String"], "Dict"),
        "svg" => (&["Dict"], "String"),
        _ => return None,
    })
}
/// The function itself.
pub fn direct(n: &str) -> Option<Direct> {
    Some(match n {
        "chart" => chart,
        "svg" => svg,
        _ => return None,
    })
}
#[cold]
fn misused(n: &str, args: &[Value]) -> String {
    let (types, _) = signature(n).expect("a function of this file");
    if types.len() != args.len() {
        return format!("{n} expects {} arguments", types.len());
    }
    let wrong = args.iter().zip(types).find_map(|(x, t)| x.check(t).err());
    wrong.unwrap_or_else(|| format!("invalid arguments to {n}"))
}
pub fn chart(args: &[Value]) -> R<Value> {
    if args.len() != NAMES.len() {
        return Err(misused("chart", args));
    }
    let all = NAMES.iter().zip(args);
    let all: Fields = all.map(|(k, v)| ((*k).into(), v.clone())).collect();
    // A mistake shows here, and not first where the chart is used.
    if [0, 3, 4, 5].iter().any(|i| !matches!(args[*i], Text(_))) {
        return Err(misused("chart", args));
    }
    Chart::read(&all)?;
    Ok(Dict(Rc::new(Fields::from([
        ("tag".into(), Text(TAG.into())),
        ("attrs".into(), Dict(Rc::new(all))),
        ("children".into(), Text("".into())),
    ]))))
}
pub fn svg(args: &[Value]) -> R<Value> {
    let [node @ Dict(_)] = args else {
        return Err(misused("svg", args));
    };
    draw(node).map(|s| Text(s.into()))
}
/// The SVG of a node.
pub fn draw(node: &Value) -> R<String> {
    let ours = matches!(node.part("tag"), Some(Text(t)) if t.as_str() == TAG);
    match node.part("attrs") {
        Some(Dict(all)) if ours => Chart::read(all).map(|c| c.draw()),
        _ => Err("svg expects what chart gives".into()),
    }
}

const MOST_VALUES: usize = 100_000;
const MOST_BARS: usize = 400;
const MOST_SERIES: usize = 8;
/// More colors of dots than this look alike to some people.
const MOST_GROUPS: usize = 3;
/// Numbers beyond this have no distance that a Float64 holds.
const LARGEST: f64 = 1e300;
/// In this order neighbors differ for people who see fewer colors.
const COLORS: [&str; MOST_SERIES] = [
    "#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647",
];
const SURFACE: &str = "#ffffff";
const INK: &str = "#191919";
const GRID: &str = "#e6e6e6";
const AXIS: &str = "#a6a6a6";
const WIDTH: f64 = 720.;
const HEIGHT: f64 = 420.;
const EDGE: f64 = 16.;
const SMALL: f64 = 12.;
/// The longest name beside a bar.
const NAME: f64 = 200.;
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Line,
    Bar,
    Scatter,
    Histogram,
}
type Numbers = Vec<Option<f64>>;
enum Places {
    Numbers(Numbers),
    Names(Vec<String>),
}
struct Chart {
    kind: Kind,
    x: Places,
    /// The name of each and its values, as many as there are places.
    series: Vec<(String, Numbers)>,
    title: String,
    x_title: String,
    y_title: String,
}
fn number(x: &Value) -> Option<f64> {
    match x {
        Value::Int(x) => Some(*x as f64),
        Value::F64(x) => Some(*x),
        Value::F32(x) => Some(f64::from(*x)),
        _ => None,
    }
}
fn numbers(what: &str, all: &Buffer) -> R<Numbers> {
    let one = |x: Value| match (number(&x), x) {
        (_, Value::Missing) => Ok(None),
        (Some(x), _) if x.abs() <= LARGEST => Ok(Some(x)),
        (Some(_), _) => Err(format!(
            "chart cannot show a number of {what}, it is too large"
        )),
        (None, x) => Err(format!("chart needs numbers in {what}, got {}", x.ty())),
    };
    all.iter().map(one).collect()
}
impl Chart {
    fn read(all: &Fields) -> R<Self> {
        let text = |k: &str| match all.get(k) {
            Some(Text(s)) => Ok(s.as_str().to_owned()),
            _ => Err(format!("chart needs text in {k}")),
        };
        let kind = match text("kind")?.as_str() {
            "line" => Kind::Line,
            "bar" => Kind::Bar,
            "scatter" => Kind::Scatter,
            "histogram" => Kind::Histogram,
            other => {
                return Err(format!(
                    "unknown chart '{other}', use \"line\", \"bar\", \"scatter\" or \"histogram\""
                ));
            }
        };
        let Some(Value::Array(x)) = all.get("x") else {
            return Err("chart needs an Array in x".into());
        };
        let none = matches!(all.get("y"), Some(Text(s)) if s.is_empty());
        let mut series = vec![];
        let x = if kind == Kind::Histogram {
            if !none {
                return Err("a histogram has only x, it counts the values itself".into());
            }
            Places::Numbers(numbers("x", x)?)
        } else {
            match all.get("y") {
                Some(Value::Array(y)) => series.push((String::new(), numbers("y", y)?)),
                Some(Dict(d)) => {
                    for (name, y) in d.iter() {
                        let Value::Array(y) = y else {
                            return Err(format!("chart needs an Array in y, '{name}' is none"));
                        };
                        series.push((name.to_string(), numbers("y", y)?))
                    }
                }
                _ if none => return Err("this chart needs x and y".into()),
                _ => return Err("chart needs an Array in y, or a Dict of them".into()),
            }
            let most = match kind {
                Kind::Scatter => MOST_GROUPS,
                _ => MOST_SERIES,
            };
            if series.len() > most {
                return Err(format!(
                    "one chart shows at most {most} groups here, make several charts"
                ));
            }
            for (_, y) in &series {
                if y.len() != x.len() {
                    return Err(format!(
                        "chart has {} values in x and {} in y",
                        x.len(),
                        y.len()
                    ));
                }
            }
            let named = |x: Value| !matches!(x, Value::Missing) && number(&x).is_none();
            match kind {
                Kind::Scatter => Places::Numbers(numbers("x", x)?),
                Kind::Line if !x.iter().any(named) => Places::Numbers(numbers("x", x)?),
                _ => {
                    let name = |x: Value| match x {
                        Text(_) | Value::Bool(_) | Value::Int(_) | Value::Missing => Ok(x.show()),
                        Value::F64(_) | Value::F32(_) => Ok(x.show()),
                        x => Err(format!("chart needs names or numbers in x, got {}", x.ty())),
                    };
                    Places::Names(x.iter().map(name).collect::<R<_>>()?)
                }
            }
        };
        let count = match &x {
            Places::Numbers(x) => x.len(),
            Places::Names(x) => x.len(),
        } * series.len().max(1);
        if kind == Kind::Bar && count > MOST_BARS {
            return Err(format!(
                "a chart shows at most {MOST_BARS} bars, group the values first or use \"line\""
            ));
        }
        if count > MOST_VALUES {
            return Err(format!(
                "a chart shows at most {MOST_VALUES} values, group the values first"
            ));
        }
        Ok(Self {
            kind,
            x,
            series,
            title: text("title")?,
            x_title: text("x_title")?,
            y_title: text("y_title")?,
        })
    }
}

/// About how wide a text is. Marks above and below Thai letters take no room.
fn width(s: &str, size: f64) -> f64 {
    let one = |c: char| match c {
        '\u{e31}' | '\u{e34}'..='\u{e3a}' | '\u{e47}'..='\u{e4e}' | '\u{300}'..='\u{36f}' => 0.,
        'i' | 'l' | 'j' | '.' | ',' | ' ' | '\'' | '|' | ':' | ';' | '!' => 0.32,
        'm' | 'w' | 'M' | 'W' | '%' | '@' => 0.92,
        'A'..='Z' => 0.7,
        '\u{0}'..='\u{7f}' => 0.6,
        '\u{e00}'..='\u{e7f}' => 0.58,
        '\u{1100}'.. => 1.05,
        _ => 0.7,
    };
    s.chars().map(one).sum::<f64>() * size
}
/// The text, or its start when there is not so much room.
fn short(s: &str, size: f64, room: f64) -> String {
    if width(s, size) <= room {
        return s.into();
    }
    let mut out = String::new();
    for c in s.chars() {
        out.push(c);
        if width(&out, size) > room - size {
            out.pop();
            break;
        }
    }
    out + "…"
}
/// With so many digits after the point.
/// `long`: thousands are apart. Not in 2026, which may be a year.
fn plain(x: f64, digits: usize, long: bool) -> String {
    let s = format!("{:.digits$}", x.abs());
    let (whole, rest) = s.split_at(s.find('.').unwrap_or(s.len()));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if long && i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',')
        }
        out.push(c)
    }
    out += rest;
    match x < 0. && s.bytes().any(|b| matches!(b, b'1'..=b'9')) {
        true => format!("-{out}"),
        false => out,
    }
}
fn odd(x: f64) -> bool {
    x != 0. && !(1e-4..1e15).contains(&x.abs())
}
/// A value of the data, with six digits that count.
fn value(x: f64) -> String {
    if x == 0. {
        return "0".into();
    }
    if odd(x) {
        let s = format!("{x:.5e}");
        let (a, b) = s.split_once('e').unwrap_or((&s, "0"));
        return format!("{}e{b}", a.trim_end_matches('0').trim_end_matches('.'));
    }
    let before = x.abs().log10().floor() as i32;
    let digits = (5 - before).clamp(0, 9) as usize;
    let s = plain(x, digits, x.abs() >= 1e4);
    match s.contains('.') {
        true => s.trim_end_matches('0').trim_end_matches('.').into(),
        false => s,
    }
}
/// From where to where an axis goes, in numbers and on the page.
struct Scale {
    low: f64,
    high: f64,
    step: f64,
    from: f64,
    to: f64,
}
/// 1, 2 or 5 with zeros.
fn nice(raw: f64) -> f64 {
    let ten = 10f64.powf(raw.log10().floor());
    let times = [1., 2., 5.].into_iter().find(|x| x * ten >= raw * 0.999);
    times.unwrap_or(10.) * ten
}
impl Scale {
    /// `wide`: the ends are numbers with a line, too.
    fn new(values: impl Iterator<Item = f64>, lines: f64, wide: bool, whole: bool) -> Self {
        let (mut low, mut high) =
            values.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        if low > high {
            (low, high) = (0., 1.)
        }
        // One value, or several that a Float64 hardly tells apart.
        if high - low <= low.abs().max(high.abs()) * 1e-12 {
            let more = match low.abs() {
                x if x.fract() == 0. && x < 1e9 => 1.,
                x => x / 10.,
            };
            (low, high) = (low - more, high + more)
        }
        let mut step = nice((high - low) / lines);
        if whole {
            step = step.max(1.)
        }
        if wide {
            (low, high) = (
                (low / step + 1e-9).floor() * step,
                (high / step - 1e-9).ceil() * step,
            )
        }
        Self {
            low,
            high,
            step,
            from: 0.,
            to: 1.,
        }
    }
    fn at(&self, x: f64) -> f64 {
        self.from + (x - self.low) / (self.high - self.low) * (self.to - self.from)
    }
    fn lines(&self) -> Vec<(f64, String)> {
        let first = (self.low / self.step - 1e-9).ceil();
        let count = ((self.high / self.step + 1e-9).floor() - first).clamp(0., 50.) as usize;
        let size = self.step.log10().floor() as i32;
        let all = (0..=count).map(|i| (first + i as f64) * self.step);
        // All of one axis are written alike.
        let far = odd(self.low.abs().max(self.high.abs())) || size < -6;
        let long = self.low.abs().max(self.high.abs()) >= 1e4;
        let name = |x: f64| match far {
            _ if x.abs() < self.step / 2. => "0".into(),
            true => {
                let digits = x.abs().log10().floor() as i32 - size;
                format!("{x:.*e}", digits.clamp(0, 15) as usize)
            }
            false => plain(x, (-size).max(0) as usize, long),
        };
        all.map(|x| (x, name(x))).collect()
    }
}
/// The width of bars for a count, and where the first begins.
fn bins(all: &[f64]) -> (f64, f64, Vec<usize>) {
    let whole = all.iter().all(|x| x.fract() == 0.);
    let lines = (all.len() as f64).log2().ceil() + 1.;
    let scale = Scale::new(all.iter().copied(), lines.clamp(1., 30.), true, whole);
    let (low, step) = (scale.low, scale.step);
    let count = ((scale.high - low) / step).round().clamp(1., 100.) as usize;
    let mut counts = vec![0; count];
    for x in all {
        // Numbers such as 0.3 are a little less than three steps of 0.1.
        let at = ((x - low) / step + 1e-9).floor().max(0.) as usize;
        counts[at.min(count - 1)] += 1
    }
    (low, step, counts)
}

struct Page(String);
impl Page {
    fn escaped(&mut self, s: &str) {
        for c in s.chars() {
            match c {
                '&' => self.0 += "&amp;",
                '<' => self.0 += "&lt;",
                '>' => self.0 += "&gt;",
                '"' => self.0 += "&quot;",
                '\'' => self.0 += "&#39;",
                // XML cannot hold these.
                c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => self.0.push(' '),
                c => self.0.push(c),
            }
        }
    }
    fn text(&mut self, (x, y): (f64, f64), look: &str, s: &str) {
        let _ = write!(self.0, "<text x=\"{x:.1}\" y=\"{y:.1}\" {look}>");
        self.escaped(s);
        self.0 += "</text>"
    }
    fn line(&mut self, a: (f64, f64), b: (f64, f64), color: &str) {
        let _ = write!(
            self.0,
            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"{color}\"/>",
            a.0, a.1, b.0, b.1
        );
    }
    /// What the pointer shows on the mark that comes with it.
    fn named(&mut self, mark: &str, name: &str) {
        self.0 += "<g><title>";
        self.escaped(name);
        let _ = write!(self.0, "</title>{mark}</g>");
    }
    fn dot(&mut self, (x, y): (f64, f64), color: &str, name: &str) {
        let mark = format!(
            "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"4\" fill=\"{color}\" stroke=\"{SURFACE}\" stroke-width=\"2\" paint-order=\"stroke\"/>"
        );
        self.named(&mark, name)
    }
    /// A bar from `base` to `tip`, with round corners there. `across`: it lies.
    fn bar(
        &mut self,
        side: (f64, f64),
        base: f64,
        tip: f64,
        across: bool,
        color: &str,
        name: &str,
    ) {
        let round = (4f64).min((side.1 - side.0) / 2.).min((tip - base).abs());
        let near = tip - round * (tip - base).signum();
        let p = |along: f64, up: f64| match across {
            true => format!("{up:.1} {along:.1}"),
            false => format!("{along:.1} {up:.1}"),
        };
        let mark = format!(
            "<path d=\"M{}L{}Q{} {}L{}Q{} {}L{}Z\" fill=\"{color}\"/>",
            p(side.0, base),
            p(side.0, near),
            p(side.0, tip),
            p(side.0 + round, tip),
            p(side.1 - round, tip),
            p(side.1, tip),
            p(side.1, near),
            p(side.1, base),
        );
        self.named(&mark, name)
    }
}
const START: &str = "font-size=\"12\" fill=\"#666666\"";
const MIDDLE: &str = "font-size=\"12\" fill=\"#666666\" text-anchor=\"middle\"";
const END: &str = "font-size=\"12\" fill=\"#666666\" text-anchor=\"end\"";
impl Chart {
    fn draw(&self) -> String {
        let count = self.series.len();
        let values = || {
            self.series
                .iter()
                .flat_map(|s| s.1.iter().copied().flatten())
        };
        let counted = match (&self.x, self.kind) {
            (Places::Numbers(x), Kind::Histogram) => {
                bins(&x.iter().copied().flatten().collect::<Vec<_>>())
            }
            _ => (0., 1., vec![]),
        };
        let empty = match &self.x {
            Places::Numbers(x) if self.kind == Kind::Histogram => x.iter().flatten().count() == 0,
            _ => values().next().is_none(),
        };
        let mut up = match self.kind {
            Kind::Histogram => {
                let most = counted.2.iter().max().copied().unwrap_or(0).max(1);
                Scale::new([0., most as f64].into_iter(), 5., true, true)
            }
            Kind::Bar => Scale::new(values().chain([0.]), 5., true, false),
            _ => Scale::new(values(), 5., true, false),
        };
        // All bars of no height still stand on a line at the bottom.
        if self.kind == Kind::Bar && values().all(|x| x == 0.) {
            up = Scale::new([0., 1.].into_iter(), 5., true, false)
        }
        let lines = up.lines();
        let names: &[String] = match &self.x {
            Places::Names(x) => x,
            Places::Numbers(_) => &[],
        };
        // What stands above the marks.
        let mut top = EDGE;
        let title = (!self.title.is_empty()).then(|| {
            top += 28.;
            top - 14.
        });
        let mut legend = vec![];
        if self.series.iter().any(|s| !s.0.is_empty()) {
            let mut x = EDGE;
            top += 22.;
            for (name, _) in &self.series {
                let name = short(name, SMALL, NAME);
                let room = width(&name, SMALL) + 36.;
                if x > EDGE && x + room > WIDTH - EDGE {
                    x = EDGE;
                    top += 20.
                }
                legend.push((x, top - 10., name));
                x += room
            }
        }
        // Lying bars have their numbers below, and their names at the side.
        let widest = lines.iter().map(|x| width(&x.1, SMALL)).fold(0., f64::max);
        let slot = (WIDTH - 2. * EDGE - widest - 12.) / names.len().max(1) as f64;
        let longest = names.iter().map(|x| width(x, SMALL)).fold(0., f64::max);
        let across = self.kind == Kind::Bar && (longest + 8. > slot || slot < 6. * count as f64);
        let (upper, side) = match across {
            true => (&self.x_title, &self.y_title),
            false => (&self.y_title, &self.x_title),
        };
        let upper_at = (!upper.is_empty()).then(|| {
            top += 22.;
            top - 8.
        });
        top += 8.;
        let left = EDGE + 8. + if across { longest.min(NAME) } else { widest };
        let right = WIDTH - EDGE - if across { 28. } else { 8. };
        let below = 24. + if side.is_empty() { 0. } else { 22. };
        let row = count as f64 * 16. + (count.max(1) - 1) as f64 * 2. + 12.;
        let height = match across {
            true => (top + row * names.len() as f64 + below + EDGE).max(160.),
            false => HEIGHT,
        };
        let bottom = height - EDGE - below;

        let mut page = Page(format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {WIDTH:.0} {height:.0}\" width=\"{WIDTH:.0}\" height=\"{height:.0}\" role=\"img\" font-family=\"system-ui, -apple-system, 'Segoe UI', 'Noto Sans Thai', Thonburi, sans-serif\" aria-label=\""
        ));
        page.escaped(match self.title.is_empty() {
            true => "chart",
            false => &self.title,
        });
        let _ = write!(
            page.0,
            "\"><rect width=\"100%\" height=\"100%\" fill=\"{SURFACE}\"/>"
        );
        if let Some(y) = title {
            let look = format!("font-size=\"16\" font-weight=\"600\" fill=\"{INK}\"");
            page.text(
                (EDGE, y),
                &look,
                &short(&self.title, 16., WIDTH - 2. * EDGE),
            )
        }
        for (i, (x, y, name)) in legend.iter().enumerate() {
            let _ = write!(
                page.0,
                "<rect x=\"{x:.1}\" y=\"{:.1}\" width=\"12\" height=\"12\" rx=\"3\" fill=\"{}\"/>",
                y - 10.,
                COLORS[i]
            );
            page.text(
                (x + 18., *y),
                &format!("font-size=\"12\" fill=\"{INK}\""),
                name,
            )
        }
        if let Some(y) = upper_at {
            page.text((EDGE, y), START, &short(upper, SMALL, WIDTH - 2. * EDGE))
        }
        if !side.is_empty() {
            let at = ((left + right) / 2., height - EDGE + 2.);
            page.text(at, MIDDLE, &short(side, SMALL, right - left))
        }
        (up.from, up.to) = if across { (left, right) } else { (bottom, top) };
        let mut free = f64::MIN;
        for (x, name) in &lines {
            let at = up.at(*x);
            // Bars and counts start at zero.
            let color = match *x == 0. && matches!(self.kind, Kind::Bar | Kind::Histogram) {
                true => AXIS,
                false => GRID,
            };
            if across {
                page.line((at, top), (at, bottom), color);
                let half = width(name, SMALL) / 2.;
                if at - half > free {
                    page.text((at, bottom + 18.), MIDDLE, name);
                    free = at + half + 8.
                }
            } else {
                page.line((left, at), (right, at), color);
                page.text((left - 8., at + 4.), END, name)
            }
        }
        if empty {
            let at = ((left + right) / 2., (top + bottom) / 2.);
            page.text(at, MIDDLE, "no data")
        }
        match self.kind {
            Kind::Bar => self.bars(&mut page, &up, names, (left, right, top, bottom), across),
            Kind::Histogram => {
                let (low, step, counts) = &counted;
                let mut along = Scale::new([0., 1.].into_iter(), 1., false, false);
                (along.low, along.high) = (*low, low + step * counts.len() as f64);
                (along.step, along.from, along.to) = (*step, left, right);
                while (along.high - along.low) / along.step > 12. {
                    along.step = nice(along.step * 1.5)
                }
                self.below(&mut page, &along, bottom);
                for (i, n) in counts.iter().enumerate().filter(|x| *x.1 > 0) {
                    let from = low + i as f64 * step;
                    let name = format!("{} – {}: {n}", value(from), value(from + step));
                    let side = (along.at(from) + 1., along.at(from + step) - 1.);
                    page.bar(side, bottom, up.at(*n as f64), false, COLORS[0], &name)
                }
            }
            Kind::Line | Kind::Scatter => {
                let wide = self.kind == Kind::Scatter;
                let (places, shown): (Numbers, Vec<String>) = match &self.x {
                    Places::Numbers(x) => {
                        let mut along = Scale::new(x.iter().copied().flatten(), 7., wide, false);
                        (along.from, along.to) = (left + 6., right - 6.);
                        self.below(&mut page, &along, bottom);
                        let at = |x: &Option<f64>| x.map(|x| along.at(x));
                        let shown = |x: &Option<f64>| x.map(value).unwrap_or_default();
                        (x.iter().map(at).collect(), x.iter().map(shown).collect())
                    }
                    Places::Names(x) => {
                        let slot = (right - left) / x.len().max(1) as f64;
                        let at = |i: usize| left + slot * (i as f64 + 0.5);
                        // As many names as there is room for.
                        let room = longest.min(NAME) + 12.;
                        let every = (room / slot).ceil().max(1.) as usize;
                        for (i, name) in x.iter().enumerate().step_by(every) {
                            let half = width(name, SMALL).min(NAME) / 2.;
                            let at = at(i).max(EDGE + half).min(WIDTH - EDGE - half);
                            page.text((at, bottom + 18.), MIDDLE, &short(name, SMALL, NAME))
                        }
                        ((0..x.len()).map(|i| Some(at(i))).collect(), x.clone())
                    }
                };
                for (i, (name, y)) in self.series.iter().enumerate() {
                    self.marks(&mut page, &up, (&places, &shown), (name, y), COLORS[i])
                }
            }
        }
        page.0 + "</svg>"
    }
    /// The numbers below the marks.
    fn below(&self, page: &mut Page, along: &Scale, bottom: f64) {
        page.line((along.from, bottom), (along.to, bottom), AXIS);
        let mut free = f64::MIN;
        for (x, name) in along.lines() {
            let half = width(&name, SMALL) / 2.;
            let at = along.at(x);
            if at - half > free {
                page.text((at, bottom + 18.), MIDDLE, &name);
                free = at + half + 8.
            }
        }
    }
    fn marks(
        &self,
        page: &mut Page,
        up: &Scale,
        (places, shown): (&Numbers, &[String]),
        (name, y): (&str, &Numbers),
        color: &str,
    ) {
        let points = || {
            places
                .iter()
                .zip(y)
                .map(|(x, y)| x.zip(y.map(|y| up.at(y))))
        };
        let all: Vec<_> = points().collect();
        if self.kind == Kind::Line {
            // A missing value leaves a gap.
            let mut path = String::new();
            let mut on = false;
            for p in &all {
                if let Some((x, y)) = p {
                    let _ = write!(path, "{}{x:.1} {y:.1}", if on { 'L' } else { 'M' });
                }
                on = p.is_some()
            }
            let _ = write!(
                page.0,
                "<path d=\"{path}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"2\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>"
            );
        }
        let few = self.kind == Kind::Scatter || all.len() <= 30;
        for (i, p) in all.iter().enumerate() {
            let near = |j: Option<usize>| j.and_then(|j| all.get(j)).is_some_and(Option::is_some);
            // One between two gaps is no line.
            let alone = !near(i.checked_sub(1)) && !near(Some(i + 1));
            if let (Some(p), Some(value_of)) = (p, y[i])
                && (few || alone)
            {
                let before = if name.is_empty() { "" } else { ", " };
                let label = format!("{name}{before}{}: {}", shown[i], value(value_of));
                page.dot(*p, color, &label)
            }
        }
    }
    fn bars(
        &self,
        page: &mut Page,
        up: &Scale,
        names: &[String],
        (left, right, top, bottom): (f64, f64, f64, f64),
        across: bool,
    ) {
        let (from, to) = if across { (top, bottom) } else { (left, right) };
        let count = self.series.len() as f64;
        let slot = (to - from) / names.len().max(1) as f64;
        let thick =
            ((slot * 0.8 - (count - 1.) * 2.) / count).clamp(1., if across { 16. } else { 24. });
        let group = thick * count + 2. * (count - 1.);
        let base = up.at(0.);
        // Numbers at the ends only where they do not fill the chart.
        let told = self.series.len() == 1 && (across || names.len() <= 20);
        for (i, name) in names.iter().enumerate() {
            let middle = from + slot * (i as f64 + 0.5);
            let shown = short(name, SMALL, NAME);
            match across {
                true => page.text((left - 8., middle + 4.), END, &shown),
                false => page.text((middle, bottom + 18.), MIDDLE, &shown),
            }
            for (j, (series, y)) in self.series.iter().enumerate() {
                let Some(y) = y[i] else { continue };
                let start = middle - group / 2. + j as f64 * (thick + 2.);
                let before = if series.is_empty() { "" } else { ", " };
                let label = format!("{series}{before}{name}: {}", value(y));
                let tip = up.at(y);
                page.bar((start, start + thick), base, tip, across, COLORS[j], &label);
                let text = value(y);
                if !told || !across && width(&text, SMALL) + 4. > slot {
                    continue;
                }
                let look =
                    |anchor| format!("font-size=\"12\" fill=\"{INK}\" text-anchor=\"{anchor}\"");
                match (across, y < 0.) {
                    (true, false) if tip + 6. + width(&text, SMALL) <= WIDTH - 2. => {
                        page.text((tip + 6., middle + 4.), &look("start"), &text)
                    }
                    (true, true) if tip - 6. - width(&text, SMALL) >= left => {
                        page.text((tip - 6., middle + 4.), &look("end"), &text)
                    }
                    (true, _) => {}
                    (false, false) => page.text((middle, tip - 6.), &look("middle"), &text),
                    (false, true) if tip + 14. < bottom => {
                        page.text((middle, tip + 14.), &look("middle"), &text)
                    }
                    (false, true) => {}
                }
            }
        }
        match across {
            true => page.line((base, top), (base, bottom), AXIS),
            false => page.line((left, base), (right, base), AXIS),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn list(all: &[f64]) -> Value {
        Value::Array(Rc::new(Buffer::Real(all.to_vec())))
    }
    fn names(all: &[&str]) -> Value {
        let all = all.iter().map(|s| Text((*s).into())).collect();
        Value::Array(Rc::new(Buffer::Mixed(all)))
    }
    fn made(kind: &str, x: Value, y: Value) -> R<String> {
        let text = |s: &str| Text(s.into());
        let node = chart(&[text(kind), x, y, text("t"), text("a"), text("b")])?;
        draw(&node)
    }
    /// The numbers after each `name="`.
    fn all_of(s: &str, name: &str) -> Vec<f64> {
        let name = format!(" {name}=\"");
        let parts = s.split(&name).skip(1);
        parts
            .filter_map(|p| p.split('"').next()?.parse().ok())
            .collect()
    }
    #[test]
    fn places_are_right() {
        let s = made("scatter", list(&[0., 5., 10.]), list(&[0., 50., 100.])).unwrap();
        let (x, y) = (all_of(&s, "cx"), all_of(&s, "cy"));
        assert_eq!(x.len(), 3);
        assert!((x[1] * 2. - x[0] - x[2]).abs() < 0.2 && x[0] < x[2]);
        assert!((y[1] * 2. - y[0] - y[2]).abs() < 0.2 && y[0] > y[2]);
        // Zero and the largest are on the lines of their numbers.
        let lines = all_of(&s, "y1");
        assert!(lines.contains(&y[0]) && lines.contains(&y[2]));
    }
    #[test]
    fn gaps_and_odd_data() {
        let y = Value::Array(Rc::new(Buffer::Mixed(vec![
            Value::Int(1),
            Value::Int(2),
            Value::Missing,
            Value::Int(-3),
        ])));
        let x = names(&["ก", "ข", "ค", "ง"]);
        let s = made("line", x.clone(), y.clone()).unwrap();
        let path = s
            .split("<path d=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        assert_eq!(
            (path.matches('M').count(), path.matches('L').count()),
            (2, 1)
        );
        assert_eq!(s.matches("<circle").count(), 3);
        let s = made("bar", x, y).unwrap();
        assert_eq!(s.matches("<path").count(), 3);
        for kind in ["line", "bar", "scatter"] {
            for (x, y) in [
                (vec![], vec![]),
                (vec![1.], vec![0.]),
                (vec![1.; 3], vec![7.; 3]),
                (vec![-1e300, 1e300], vec![1e300, -1e300]),
                (vec![1e-300, 2e-300], vec![0., 1e-300]),
                (vec![1e16, 1e16 + 2.], vec![-1e16, -1e16 - 2.]),
                (vec![0.1, 0.2, 0.3], vec![-5., -6., -7.]),
            ] {
                let s = made(kind, list(&x), list(&y)).unwrap();
                assert!(
                    !s.contains("NaN") && !s.contains("inf"),
                    "{kind} {x:?}: {s}"
                );
                assert_eq!(s.contains("no data"), x.is_empty());
                assert!(s.len() < 20_000);
            }
        }
        for x in [&[][..], &[3.], &[2.; 9], &[-1e300, 1e300], &[0.1, 0.2, 0.3]] {
            let s = made("histogram", list(x), Text("".into())).unwrap();
            assert!(!s.contains("NaN") && !s.contains("inf"), "{x:?}: {s}");
        }
        for x in [f64::NAN, f64::INFINITY, 1e301] {
            assert!(made("bar", names(&["a"]), list(&[x])).is_err())
        }
    }
    #[test]
    fn every_value_is_in_one_bar() {
        let mut state = 7;
        for count in 1..60 {
            let whole = count % 2 == 0;
            let one = |_| {
                let x = crate::small::random(&mut state) * 9. - 4.;
                if whole {
                    x.round()
                } else {
                    (x * 10.).round() / 10.
                }
            };
            let all: Vec<f64> = (0..count).map(one).collect();
            let (low, step, counts) = bins(&all);
            assert_eq!(counts.iter().sum::<usize>(), count);
            for (i, n) in counts.iter().enumerate() {
                let from = low + step * i as f64 - step * 1e-6;
                let last = i + 1 == counts.len();
                let to = from + step * if last { 1.00001 } else { 1. };
                let there = all.iter().filter(|x| (from..to).contains(x)).count();
                assert_eq!(there, *n, "{all:?} {low} {step} {i}")
            }
        }
    }
    #[test]
    fn data_is_only_text() {
        let bad = "</svg><script>alert(1)</script>\u{0}\"'&";
        let y = Dict(Rc::new(Fields::from([(bad.into(), list(&[1.]))])));
        let node = chart(&[
            Text("bar".into()),
            names(&[bad]),
            y,
            Text(bad.into()),
            Text(bad.into()),
            Text(bad.into()),
        ]);
        let s = draw(&node.unwrap()).unwrap();
        assert_eq!(
            (s.matches("<svg").count(), s.matches("</svg>").count()),
            (1, 1)
        );
        assert!(!s.contains("<script") && !s.contains('\u{0}') && s.contains("&lt;script&gt;"));
    }
    #[test]
    fn numbers_read_well() {
        for (x, s) in [
            (0., "0"),
            (12.5, "12.5"),
            (1234.5678, "1234.57"),
            (98000.5, "98,000.5"),
            (-1250000., "-1,250,000"),
            (0.1 + 0.2, "0.3"),
            (1e20, "1e20"),
            (-1.5e-7, "-1.5e-7"),
        ] {
            assert_eq!(value(x), s)
        }
        let scale = Scale::new([0., 0.3].into_iter(), 5., true, false);
        let shown: Vec<_> = scale.lines().into_iter().map(|x| x.1).collect();
        assert_eq!(shown, ["0", "0.1", "0.2", "0.3"]);
    }
}
