// Conditions and calculations over the rows of a table, such as
// `price * (1 + tax) > limit && !is_na(note)`.
//
// The parser writes one as an Array that starts with what to do: ["column", name],
// ["value", x], ["either", name, x], ["is_na", a], ["!", a] or [operator, a, b].
use super::*;
use frame::{calculate, compare, matching};
use groups::Rows;

enum Part {
    /// In line with the columns of the table, also for rows that a filter left out.
    Column(Rc<Buffer>),
    One(Value),
}
struct Node<'a> {
    what: Str,
    all: &'a Buffer,
}
impl<'a> Node<'a> {
    fn of(all: &'a Buffer) -> R<Self> {
        match all.get(0) {
            Some(Value::String(what)) => Ok(Self { what, all }),
            _ => Err("invalid formula".into()),
        }
    }
    fn get(&self, i: usize) -> R<Value> {
        self.all.get(i).ok_or_else(|| "invalid formula".into())
    }
    fn name(&self) -> R<Str> {
        match self.get(1)? {
            Value::String(name) => Ok(name),
            _ => Err("invalid formula".into()),
        }
    }
    fn under(&self, i: usize) -> R<Rc<Buffer>> {
        match self.get(i)? {
            Value::Array(all) => Ok(all),
            _ => Err("invalid formula".into()),
        }
    }
}
/// The rows for which a condition holds. A comparison with a missing value never does, and
/// neither does the opposite of one.
pub fn filter(df: &Frame, f: &Buffer, workers: usize) -> R<RowMap> {
    holds(df, df, f, true, workers)
}
/// The new column that a calculation or a condition gives.
pub fn column(df: &Frame, alias: &str, f: &Buffer, workers: usize) -> R<Rc<Buffer>> {
    let n = source_len(df);
    Ok(match part(df, df, alias, f, workers)? {
        Part::Column(c) => c,
        Part::One(x) => match x {
            Value::Int(_)
            | Value::F64(_)
            | Value::F32(_)
            | Value::String(_)
            | Value::Bool(_)
            | Value::Missing => Rc::new(vec![x; n].into()),
            x => return Err(format!("a column cannot hold {}", x.ty())),
        },
    })
}
fn source_len(df: &Frame) -> usize {
    df.columns.first().map_or(0, |c| c.1.len())
}
fn only(df: &Frame, rows: RowMap) -> Frame {
    let mut new = df.clone();
    new.rows = Some(Rc::new(rows));
    new
}
/// `whole` is the table before parts of the condition left rows out.
fn holds(whole: &Frame, df: &Frame, f: &Buffer, wanted: bool, workers: usize) -> R<RowMap> {
    let node = Node::of(f)?;
    let every = |yes: bool| RowMap::Ids(if yes { df.indices().collect() } else { vec![] });
    match (node.what.as_str(), wanted) {
        ("!", _) => return holds(whole, df, &*node.under(1)?, !wanted, workers),
        // The second is only for the rows that the first does not settle, so that
        // `n != 0 && total / n > 5` never divides by zero.
        ("&&", true) | ("||", false) => {
            let first = holds(whole, df, &*node.under(1)?, wanted, workers)?;
            return holds(whole, &only(df, first), &*node.under(2)?, wanted, workers);
        }
        ("&&", false) | ("||", true) => {
            let mut marks = vec![false; source_len(df)];
            let first = holds(whole, df, &*node.under(1)?, wanted, workers)?;
            (0..first.len()).for_each(|i| marks[first.at(i)] = true);
            let rest = df.indices().filter(|&i| !marks[i]).collect();
            let rest = only(df, RowMap::Ids(rest));
            let second = holds(whole, &rest, &*node.under(2)?, wanted, workers)?;
            (0..second.len()).for_each(|i| marks[second.at(i)] = true);
            return Ok(RowMap::Ids(df.indices().filter(|&i| marks[i]).collect()));
        }
        ("is_na", _) => {
            return Ok(match part(whole, df, "", &*node.under(1)?, workers)? {
                Part::One(x) => every(matches!(x, Value::Missing) == wanted),
                Part::Column(c) => {
                    let missing = |i: &usize| matches!(c.get(*i), Some(Value::Missing));
                    RowMap::Ids(df.indices().filter(|i| missing(i) == wanted).collect())
                }
            });
        }
        _ => (),
    }
    let rows = Rows::of(df);
    let Some(op) = test(&node.what, wanted) else {
        return match part(whole, df, "", f, workers)? {
            Part::One(Value::Bool(x)) => Ok(every(x == wanted)),
            Part::One(x) => Err(format!("expected Bool, got {}", x.ty())),
            Part::Column(c) => match df.indices().find_map(|i| match c.get(i) {
                Some(Value::Bool(_) | Value::Missing) | None => None,
                Some(x) => Some(x),
            }) {
                Some(x) => Err(format!("expected a condition, got a column of {}", x.ty())),
                None => matching(&c, "column", "==", &Value::Bool(wanted), &rows, workers),
            },
        };
    };
    let sides = (
        part(whole, df, "", &*node.under(1)?, workers)?,
        part(whole, df, "", &*node.under(2)?, workers)?,
    );
    let key = Node::of(&*node.under(1)?)?
        .name()
        .unwrap_or("column".into());
    match sides {
        (Part::Column(c), Part::One(x)) => matching(&c, &key, op, &x, &rows, workers),
        (Part::One(x), Part::Column(c)) => {
            let turned = match op {
                "<" => ">",
                "<=" => ">=",
                ">" => "<",
                ">=" => "<=",
                op => op,
            };
            matching(&c, "column", turned, &x, &rows, workers)
        }
        (Part::Column(a), Part::Column(b)) => {
            let mut found = vec![];
            for i in rows.iter() {
                let (Some(x), Some(y)) = (a.get(i), b.get(i)) else {
                    return Err("invalid formula".into());
                };
                if matches!(x, Value::Missing) || matches!(y, Value::Missing) {
                    continue;
                }
                let order = compare(&x, &y)?;
                if match op {
                    "<" => order.is_lt(),
                    "<=" => order.is_le(),
                    ">" => order.is_gt(),
                    ">=" => order.is_ge(),
                    "==" => order.is_eq(),
                    _ => order.is_ne(),
                } {
                    found.push(i)
                }
            }
            Ok(RowMap::Ids(found))
        }
        (Part::One(x), Part::One(y)) => match x.binary(op, y)? {
            Value::Bool(x) => Ok(every(x)),
            x => Err(format!("expected Bool, got {}", x.ty())),
        },
    }
}
/// The comparison, or its opposite.
fn test(op: &str, wanted: bool) -> Option<&'static str> {
    const PAIRS: [(&str, &str); 6] = [
        ("<", ">="),
        (">=", "<"),
        (">", "<="),
        ("<=", ">"),
        ("==", "!="),
        ("!=", "=="),
    ];
    let found = PAIRS.iter().find(|p| p.0 == op)?;
    Some(if wanted { found.0 } else { found.1 })
}
fn part(whole: &Frame, df: &Frame, alias: &str, f: &Buffer, workers: usize) -> R<Part> {
    let node = Node::of(f)?;
    let op = match node.what.as_str() {
        "column" => return Ok(Part::Column(df.col(&node.name()?)?.clone())),
        "either" => {
            return match df.col(&node.name()?) {
                Ok(c) => Ok(Part::Column(c.clone())),
                Err(_) => given(whole, node.get(2)?),
            };
        }
        "value" => return given(whole, node.get(1)?),
        op @ ("+" | "-" | "*" | "/" | "%") => op,
        "&&" | "||" | "!" | "is_na" => return truth(whole, df, f, workers).map(Part::Column),
        what if test(what, true).is_some() => {
            return truth(whole, df, f, workers).map(Part::Column);
        }
        _ => return Err("invalid formula".into()),
    };
    let side = |i: usize| match part(whole, df, alias, &*node.under(i)?, workers)? {
        // In a calculation, a text can only be the name of a column.
        Part::One(Value::String(name)) => Ok::<_, String>(Part::Column(df.col(&name)?.clone())),
        part => Ok(part),
    };
    let rows = Rows::of(df);
    let run = |a: &Buffer, b| calculate(a, b, op, &rows, alias, workers);
    Ok(Part::Column(Rc::new(match (side(1)?, side(2)?) {
        (Part::Column(a), Part::Column(b)) => run(&a, Ok(&*b))?,
        (Part::Column(a), Part::One(b)) => {
            b.num()?;
            run(&a, Err(&b))?
        }
        (Part::One(a), Part::Column(b)) => {
            let n = source_len(df);
            let all = match a {
                Value::Int(x) => Buffer::Int(vec![x; n]),
                a => Buffer::Real(vec![a.num()?; n]),
            };
            run(&all, Ok(&*b))?
        }
        (Part::One(a), Part::One(b)) => return a.binary(op, b).map(Part::One),
    })))
}
/// A value from the program. An Array has one for every row.
fn given(df: &Frame, x: Value) -> R<Part> {
    let Value::Array(all) = x else {
        return Ok(Part::One(x));
    };
    if all.len() != df.len() {
        return Err(format!(
            "expected {} values, one for each row, got {}",
            df.len(),
            all.len()
        ));
    }
    if df.rows.is_none() {
        return Ok(Part::Column(all));
    }
    let mut new = vec![Value::Missing; source_len(df)];
    for (i, x) in df.indices().zip(all.iter()) {
        new[i] = x
    }
    Ok(Part::Column(Rc::new(new.into())))
}
/// Whether a condition holds in each row, or missing where nobody can tell.
fn truth(whole: &Frame, df: &Frame, f: &Buffer, workers: usize) -> R<Rc<Buffer>> {
    let (yes, no) = (
        holds(whole, df, f, true, workers)?,
        holds(whole, df, f, false, workers)?,
    );
    let mut all = vec![Value::Missing; source_len(df)];
    for (rows, x) in [(yes, true), (no, false)] {
        (0..rows.len()).for_each(|i| all[rows.at(i)] = Value::Bool(x))
    }
    Ok(Rc::new(all.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Random(u64);
    impl Random {
        fn below(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(0x5851f42d4c957f2d).wrapping_add(11);
            (self.0 >> 33) % n
        }
    }
    /// What one row gives, worked out without any of the code above. A missing value makes a
    /// calculation or a comparison missing, `Err` is for a division by zero anywhere in it.
    type Row = [Option<Value>; 4];
    enum Tree {
        Column(usize),
        One(i64),
        Calc(char, Box<[Tree; 2]>),
        Test(&'static str, Box<[Tree; 2]>),
        Both(bool, Box<[Tree; 2]>),
        Not(Box<Tree>),
        Missing(Box<Tree>),
        Flag,
    }
    use Tree::*;
    const NAMES: [&str; 3] = ["a", "b", "c"];
    fn number(r: &mut Random, deep: u64) -> Tree {
        if deep == 0 || r.below(3) == 0 {
            return match r.below(4) {
                0 => One(r.below(7) as i64 - 3),
                n => Column(n as usize - 1),
            };
        }
        let op = ['+', '-', '*', '/', '%'][r.below(5) as usize];
        Calc(op, Box::new([number(r, deep - 1), number(r, deep - 1)]))
    }
    fn condition(r: &mut Random, deep: u64) -> Tree {
        let under = deep.saturating_sub(1);
        match r.below(if deep == 0 { 4 } else { 9 }) {
            0..3 => {
                let op = ["<", "<=", "==", "!=", ">", ">="][r.below(6) as usize];
                Test(op, Box::new([number(r, under), number(r, under)]))
            }
            3 => Flag,
            4 => Missing(Box::new(number(r, under))),
            5 => Not(Box::new(condition(r, under))),
            n => Both(
                n % 2 == 0,
                Box::new([condition(r, under), condition(r, under)]),
            ),
        }
    }
    impl Tree {
        fn source(&self) -> String {
            match self {
                Column(i) => NAMES[*i].into(),
                One(x) if *x < 0 => format!("({x})"),
                One(x) => x.to_string(),
                Calc(op, p) => format!("({} {op} {})", p[0].source(), p[1].source()),
                Test(op, p) => format!("{} {op} {}", p[0].source(), p[1].source()),
                Both(and, p) => {
                    let op = if *and { "&&" } else { "||" };
                    format!("({} {op} {})", p[0].source(), p[1].source())
                }
                Not(x) => format!("!({})", x.source()),
                Missing(x) => format!("is_na({})", x.source()),
                Flag => "flags".into(),
            }
        }
        fn has_column(&self) -> bool {
            match self {
                Column(_) | Flag => true,
                One(_) => false,
                Calc(_, p) | Test(_, p) | Both(_, p) => p.iter().any(Self::has_column),
                Not(x) | Missing(x) => x.has_column(),
            }
        }
        fn number(&self, row: &Row) -> R<Option<Value>> {
            Ok(match self {
                Column(i) => row[*i].clone(),
                One(x) => Some(Value::Int(*x)),
                Calc(op, p) => match (p[0].number(row)?, p[1].number(row)?) {
                    (Some(Value::Int(a)), Some(Value::Int(b))) => Some(Value::Int(match op {
                        '+' => a + b,
                        '-' => a - b,
                        '*' => a * b,
                        '/' => a.checked_div(b).ok_or("zero")?,
                        _ => a.checked_rem(b).ok_or("zero")?,
                    })),
                    (Some(a), Some(b)) => {
                        let (a, b) = (a.num()?, b.num()?);
                        if b == 0. && matches!(op, '/' | '%') {
                            return Err("zero".into());
                        }
                        Some(Value::F64(match op {
                            '+' => a + b,
                            '-' => a - b,
                            '*' => a * b,
                            '/' => a / b,
                            _ => a % b,
                        }))
                    }
                    _ => None,
                },
                _ => unreachable!(),
            })
        }
        fn holds(&self, row: &Row) -> R<Option<bool>> {
            Ok(match self {
                Test(op, p) => match (p[0].number(row)?, p[1].number(row)?) {
                    (Some(a), Some(b)) => {
                        let order = a.num()?.partial_cmp(&b.num()?).unwrap();
                        Some(match *op {
                            "<" => order.is_lt(),
                            "<=" => order.is_le(),
                            "==" => order.is_eq(),
                            "!=" => order.is_ne(),
                            ">" => order.is_gt(),
                            _ => order.is_ge(),
                        })
                    }
                    _ => None,
                },
                Both(and, p) => match (p[0].holds(row)?, p[1].holds(row)?) {
                    (Some(x), _) | (_, Some(x)) if x != *and => Some(x),
                    (Some(_), Some(x)) => Some(x),
                    _ => None,
                },
                Not(x) => x.holds(row)?.map(|x| !x),
                Missing(x) => Some(x.number(row)?.is_none()),
                Flag => match &row[3] {
                    Some(Value::Bool(x)) => Some(*x),
                    _ => None,
                },
                _ => unreachable!(),
            })
        }
    }
    #[test]
    fn formulas_match_one_row_at_a_time() {
        let mut r = Random(77);
        let (mut fine, mut wrong) = (0, 0);
        for round in 0..3000 {
            let n = r.below(12);
            let rows = (0..n)
                .map(|_| {
                    let mut maybe = |x: Value| (r.below(5) > 0).then_some(x);
                    [
                        maybe(Value::Int(round % 5 - 2)),
                        maybe(Value::F64(round as f64 % 7. / 2. - 1.)),
                        maybe(Value::Int(round % 3)),
                        maybe(Value::Bool(true)),
                    ]
                })
                .enumerate()
                .map(|(i, mut row)| {
                    // Other numbers in each row.
                    let i = i as i64;
                    for x in row.iter_mut().flatten() {
                        *x = match &*x {
                            Value::Int(x) => Value::Int((x + i * 7) % 5 - 1),
                            Value::F64(x) => Value::F64((x + i as f64) % 3.),
                            _ => Value::Bool((round + i) % 3 > 0),
                        }
                    }
                    row
                })
                .collect::<Vec<Row>>();
            let list = |k: usize| {
                let all = rows.iter().map(|row| match &row[k] {
                    None => "na()".into(),
                    Some(Value::F64(x)) => format!("{x:?}"),
                    Some(x) => x.to_string(),
                });
                format!("[{}]", all.collect::<Vec<_>>().join(", "))
            };
            // Half of the time after rows were left out.
            let some = r.below(2) == 0;
            let seen = |i: usize| !some || !i.is_multiple_of(3);
            let flags = rows.iter().enumerate().filter(|(i, _)| seen(*i));
            let flags = flags.map(|(_, row)| match &row[3] {
                None => "na()".to_owned(),
                Some(x) => x.to_string(),
            });
            let mut src = format!(
                "all = dataframe({{\"i\": [{}], \"a\": {}, \"b\": {}, \"c\": {}}})\nflags = [{}]\n",
                (0..n).map(|i| i.to_string()).collect::<Vec<_>>().join(", "),
                list(0),
                list(1),
                list(2),
                flags.collect::<Vec<_>>().join(", ")
            );
            src += if some {
                "t = all |> filter(i % 3 > 0)\n"
            } else {
                "t = all\n"
            };
            let test = condition(&mut r, 3);
            let sum = number(&mut r, 3);
            if !test.has_column() || !sum.has_column() {
                continue;
            }
            let run = |last: &str| -> R<Vec<Value>> {
                let mut vm = Vm::default();
                vm.execute(&format!("{src}out = {last}\n"), false)?;
                let Value::Array(all) = vm.lookup("out")?.0.clone() else {
                    panic!("no array")
                };
                Ok(all.iter().collect())
            };
            let kept = |f: &dyn Fn(usize, &Row) -> R<Option<Value>>| -> R<Vec<Value>> {
                let mut out = vec![];
                for (i, row) in rows.iter().enumerate().filter(|(i, _)| seen(*i)) {
                    out.extend(f(i, row)?)
                }
                Ok(out)
            };
            let or_na = |x: Option<Value>| Some(x.unwrap_or(Value::Missing));
            let (test_src, sum_src) = (test.source(), sum.source());
            for (last, right) in [
                (
                    format!("(t |> filter({test_src})).i"),
                    kept(&|i, row| {
                        Ok((test.holds(row)? == Some(true)).then_some(Value::Int(i as i64)))
                    }),
                ),
                (
                    format!("(t |> mutate(y = {test_src})).y"),
                    kept(&|_, row| Ok(or_na(test.holds(row)?.map(Value::Bool)))),
                ),
                (
                    format!("(t |> mutate(y = {sum_src})).y"),
                    kept(&|_, row| Ok(or_na(sum.number(row)?))),
                ),
            ] {
                match (run(&last), right) {
                    (Ok(got), Ok(right)) => {
                        assert_eq!(got, right, "{round}: {src}{last}");
                        fine += 1
                    }
                    // A division by zero that a part before it may have left out.
                    (_, Err(_)) => wrong += 1,
                    // Two plain numbers are divided once, also when the table has no rows.
                    (Err(e), Ok(_))
                        if e.ends_with("division by zero") && !(0..n as usize).any(seen) =>
                    {
                        wrong += 1
                    }
                    (Err(e), _) => panic!("{round}: {src}{last}\n{e}"),
                }
            }
        }
        assert!(fine > 3000 && wrong > 300, "{fine} {wrong}")
    }
}
