// The conditions of `filter` and the calculations of `mutate`, in which a name can be a
// column, e.g. `df |> filter(price * qty > limit && !is_na(note))`.
use super::*;

enum Row {
    Column(Expr),
    /// The column with this name if the table has one, otherwise the variable.
    Either(Expr, Expr),
    /// The same for every row.
    Value(Expr),
    One(&'static str, Box<Row>),
    Both(Operator, Box<Row>, Box<Row>),
}
impl Row {
    /// What `formula` reads: what to do, then with what.
    fn expr(self) -> Expr {
        let node = |what: &str, mut with: Vec<Expr>| {
            with.insert(0, text(what));
            Expr::Array(with)
        };
        match self {
            Self::Column(name) => node("column", vec![name]),
            Self::Either(name, x) => node("either", vec![name, x]),
            Self::Value(x) => node("value", vec![x]),
            Self::One(what, a) => node(what, vec![a.expr()]),
            Self::Both(op, a, b) => node(op.text(), vec![a.expr(), b.expr()]),
        }
    }
}
fn text(s: &str) -> Expr {
    Expr::Lit(Value::String(s.into()))
}
impl Parser {
    /// One column compared with a value is by far the most common, and needs no more than
    /// the three.
    pub(super) fn condition(&mut self) -> R<Vec<Expr>> {
        Ok(match self.row(0, false)? {
            Row::Both(op @ Operator::Test(_), a, b) => match (*a, *b) {
                (Row::Column(name) | Row::Either(name, _), Row::Value(x)) => {
                    vec![name, text(op.text()), x]
                }
                (a, b) => vec![Row::Both(op, Box::new(a), Box::new(b)).expr()],
            },
            Row::Both(Operator::Calc(_), ..) | Row::Value(_) => {
                return Err("expected comparison after filter column".into());
            }
            row => vec![row.expr()],
        })
    }
    pub(super) fn calculation(&mut self) -> R<Vec<Expr>> {
        // Alone, a text is what every row gets.
        let alone = self.peek().starts_with('"') && self.tokens[self.i + 1].1 == ")";
        Ok(match self.row(0, alone)? {
            Row::Both(op @ Operator::Calc(_), a, b) => match (*a, *b) {
                (Row::Column(name), Row::Column(x) | Row::Value(x)) => {
                    vec![name, text(op.text()), x]
                }
                (a, b) => vec![Row::Both(op, Box::new(a), Box::new(b)).expr()],
            },
            row => vec![row.expr()],
        })
    }
    /// `right` says that this is on the right of a comparison, where a name is a variable if
    /// there is one, and a text is no name of a column.
    fn row(&mut self, min: u8, right: bool) -> R<Row> {
        self.enter()?;
        let mut a = self.row_start(right)?;
        while let Some(prec) = binding(self.peek()) {
            if prec < min {
                break;
            }
            let op = self.pop();
            let op = Operator::parse(&op).ok_or("expected arithmetic operator")?;
            let right = match op {
                Operator::Test(_) => true,
                _ => right,
            };
            a = match (a, self.row(prec + 1, right)?) {
                (Row::Value(a), Row::Value(b)) => {
                    Row::Value(Expr::Binary(op, Box::new(a), Box::new(b)))
                }
                (a, b) => Row::Both(op, Box::new(a), Box::new(b)),
            }
        }
        self.depth -= 1;
        Ok(a)
    }
    fn row_start(&mut self, right: bool) -> R<Row> {
        if self.take("(") {
            let a = self.row(0, right)?;
            self.need(")")?;
            return Ok(a);
        }
        if self.take("!") {
            return Ok(match self.row(7, right)? {
                Row::Value(x) => Row::Value(Expr::Not(Box::new(x))),
                a => Row::One("!", Box::new(a)),
            });
        }
        if self.take("-") {
            let (op, zero) = (Operator::Calc(Op::Sub), Expr::Lit(Value::Int(0)));
            return Ok(match self.row(7, right)? {
                Row::Value(x) => Row::Value(Expr::Binary(op, Box::new(zero), Box::new(x))),
                a => Row::Both(op, Box::new(Row::Value(zero)), Box::new(a)),
            });
        }
        let next = self.tokens.get(self.i + 1).map_or("", |t| t.1.as_str());
        let is_text = self.peek().starts_with('"');
        let is_name = self.peek().starts_with(name_start)
            && !matches!(self.peek(), "true" | "false")
            && !matches!(next, "." | "[" | "(")
            && !(self.peek() == "f" && next.starts_with('"'));
        if self.peek() == "is_na" && next == "(" {
            self.pop();
            self.pop();
            let a = self.row(0, false)?;
            self.need(")")?;
            return Ok(match a {
                Row::Value(x) => Row::Value(Expr::Call("is_na".into(), vec![x])),
                a => Row::One("is_na", Box::new(a)),
            });
        }
        if !(is_name || is_text && !right) {
            return Ok(Row::Value(self.expr(7)?));
        }
        let known = is_name && self.known(self.peek());
        let column = self.column_name()?;
        let Expr::Lit(Value::String(name)) = &column else {
            unreachable!()
        };
        let variable = Expr::Name(name.as_str().into());
        Ok(match (known, right) {
            (false, _) => Row::Column(column),
            (true, true) => Row::Value(variable),
            (true, false) => Row::Either(column, variable),
        })
    }
    fn known(&self, name: &str) -> bool {
        self.scopes.iter().any(|all| all.contains(name))
    }
}
