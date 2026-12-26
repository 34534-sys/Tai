// Values that become part of an SQL statement.
//
//     db_query(db, "select * from users where name = '" + name + "'", [])
//
// Whoever chooses `name` can choose what the statement does. A `?` in the text with the value
// in the list cannot do that. So this finds statements that are put together with a value that
// is not in the program itself, also when that happens in a variable or another function.
use super::*;

/// What is known about functions. They are checked after the ones they call.
#[derive(Default)]
pub(super) struct Found<'a> {
    /// The parameters that become an SQL statement as they are.
    takes: HashMap<&'a str, HashSet<usize>>,
    /// Functions that give a text with such a value in it.
    gives: HashSet<&'a str>,
    /// The function that is checked now, with its parameters.
    now: Option<(&'a str, &'a Function)>,
}
const NOTE: &str = "a value becomes part of this SQL statement and could change what it does, \
                    write ? in the statement and put the value in the list after it";

impl<'a> Checker<'a> {
    /// Whether the text may come from outside of the program, at least in part.
    fn is_open(&self, e: &'a Expr) -> bool {
        match e {
            Expr::Lit(_) => false,
            Expr::Name(n) if let Some(var) = self.var(n) => {
                var.open.get() && !matches!(var.ty, "Int" | "Float32" | "Float64" | "Bool")
            }
            Expr::Array(all) => all.iter().any(|x| self.is_open(x)),
            Expr::Binary(Operator::Calc(_), a, b) => self.is_open(a) || self.is_open(b),
            Expr::Binary(..) | Expr::Not(_) => false,
            Expr::Call(n, args) if self.makes_text(n) => args.iter().any(|x| self.is_open(x)),
            // These give numbers whatever they get.
            Expr::Call(n, _) if !self.defs.contains_key(&*n.name) => !matches!(
                &**n,
                "len" | "int" | "parse_int" | "parse_float" | "nrow" | "ncol" | "clock_ms"
            ),
            _ => true,
        }
    }
    fn makes_text(&self, n: &str) -> bool {
        let known = matches!(
            n,
            "str" | "join" | "replace" | "trim" | "upper" | "lower" | "slice"
        );
        known && !self.defs.contains_key(n)
    }
    /// Whether the text was put together with a part that is open.
    fn is_joined(&self, e: &'a Expr) -> bool {
        match e {
            Expr::Name(n) => self.var(n).is_some_and(|var| var.joined.get()),
            Expr::Binary(Operator::Calc(ir::Op::Add), ..) => self.is_open(e),
            Expr::Call(n, args) if self.makes_text(n) => {
                matches!(&**n, "join" | "replace") && self.is_open(e)
                    || args.iter().any(|x| self.is_joined(x))
            }
            Expr::Call(n, _) => self.sql.borrow().gives.contains(&*n.name),
            _ => false,
        }
    }
    /// A variable gets this value, maybe after others.
    pub(super) fn follow(&self, var: &Known, e: &'a Expr, first: bool) {
        if self.has_sql {
            var.open.set(self.is_open(e) || !first && var.open.get());
            var.joined
                .set(self.is_joined(e) || !first && var.joined.get());
        }
    }
    /// Whether the elements of this may come from outside.
    pub(super) fn open_items(&self, e: &'a Expr) -> bool {
        !self.has_sql || self.is_open(e)
    }
    pub(super) fn enter(&self, now: Option<(&'a str, &'a Function)>) {
        self.sql.borrow_mut().now = now
    }
    pub(super) fn gives(&self, e: &'a Expr) {
        if self.has_sql && self.is_joined(e) {
            let mut sql = self.sql.borrow_mut();
            if let Some((n, _)) = sql.now {
                sql.gives.insert(n);
            }
        }
    }
    /// Looks at a call after the types of its arguments.
    pub(super) fn sql_call(&self, n: &str, args: &'a [Expr]) {
        if !self.has_sql {
            return;
        }
        let statement = matches!(n, "db_execute" | "db_many" | "db_query" | "db_frame");
        let places: Vec<_> = if statement {
            vec![1]
        } else {
            let sql = self.sql.borrow();
            sql.takes.get(n).into_iter().flatten().copied().collect()
        };
        for e in places.into_iter().filter_map(|i| args.get(i)) {
            if self.is_joined(e) {
                let note = (self.line.get(), at_line(&self.line.get(), NOTE.into()));
                let mut all = self.sql_notes.borrow_mut();
                if !all.contains(&note) {
                    all.push(note)
                }
            } else if let Expr::Name(name) = e {
                let mut sql = self.sql.borrow_mut();
                if let Some((n, f)) = sql.now
                    && let Some(i) = f.0.iter().position(|(p, _)| **p == *name.name)
                {
                    sql.takes.entry(n).or_default().insert(i);
                }
            }
        }
    }
}
